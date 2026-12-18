use crate::carddb::CardDb;
use crate::gamestate::{Entity, GameMode, GameTracker, PlayerMeta};
use crate::secrets::Event;
use regex::Regex;
use std::sync::OnceLock;

/// Power.log 解析上下文（用于追踪缩进子行 `tag=XXX value=YYY` 属于哪个实体）
#[derive(Debug, Default)]
pub struct PowerParser {
    current_target: ParseTarget,
    blocks: Vec<i32>,
    burned_info: usize,
    last_affected: Option<(i32, i32)>,
}

#[derive(Debug, Default, Clone)]
enum ParseTarget {
    #[default]
    None,
    GameEntity,
    Player(i32), // player_id
    Entity(i32), // entity_id
}

impl PowerParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// 逐行解析 Power.log（只解析 GameState.DebugPrintPower / DebugPrintGame，彻底避免 PowerTaskList 重复计数）
    pub fn parse_line(&mut self, line: &str, tracker: &mut GameTracker, db: &CardDb) -> bool {
        // 玩家点击确认后可能还要等对手换牌，这时 STEP 仍是 BEGIN_MULLIGAN。
        if line.contains("GameState.SendChoices() - id=") {
            if line.contains("ChoiceType=MULLIGAN") {
                tracker.mulligan_submitted = true;
                return true;
            }
            if line.contains("ChoiceType=GENERAL") {
                return tracker.deck_order.clear_discover();
            }
        }
        if let Some(idx) = line.find("GameState.DebugPrintGame() - ") {
            let payload = line[idx + "GameState.DebugPrintGame() - ".len()..].trim();
            return self.parse_game_meta(payload, tracker);
        }

        let Some(idx) = line.find("GameState.DebugPrintPower() - ") else {
            return tracker.deck_choice(line, db);
        };
        let raw_payload = &line[idx + "GameState.DebugPrintPower() - ".len()..];
        let payload = raw_payload.trim();
        if payload.is_empty() {
            return false;
        }

        // 伤害只采用同一实体紧邻的 LAST_AFFECTED_BY，防止复用旧伤害来源。
        if !payload.starts_with("TAG_CHANGE") {
            self.last_affected = None;
        }
        // 1. 缩进属性行 tag=XXX value=YYY
        if payload.starts_with("tag=") {
            if let Some((tag, val)) = parse_tag_value(payload) {
                self.apply_sub_tag(tag, val, tracker, db);
                return true;
            }
            return false;
        }

        // 非缩进新事件行，先清理当前目标
        self.current_target = ParseTarget::None;

        if self.burned_info > 0 {
            if payload.starts_with("Info[") {
                self.burned_info -= 1;
                let raw = payload.split_once(" = ").map(|(_, s)| s).unwrap_or_default();
                if let Some(id) = extract_entity_id(raw).or_else(|| raw.parse().ok()) {
                    if let Some(e) = tracker.entities.get_mut(&id) {
                        e.deck.burned = true;
                        if matches!(e.zone.as_str(), "GRAVEYARD" | "REMOVEDFROMGAME") {
                            tracker.deck_events.verify_exit(id, true);
                        }
                    }
                }
                return true;
            }
            self.burned_info = 0;
        }
        if payload.starts_with("META_DATA - Meta=BURNED_CARD ") {
            self.burned_info = payload
                .split_once("InfoCount=")
                .and_then(|(_, s)| s.parse().ok())
                .unwrap_or(1);
            return true;
        }

        if payload == "CREATE_GAME" {
            self.blocks.clear();
            tracker.reset_match();
            tracker.timing.game = Some(crate::match_info::log_instant(line));
            return true;
        }

        if payload.ends_with("tag=STEP value=MAIN_READY") && tracker.timing.ready_turn != Some(tracker.turn) {
            let is_mine = tracker
                .players
                .get(&tracker.local_player_id)
                .is_some_and(|p| p.current_player);
            tracker
                .timing
                .on_turn_ready(tracker.turn, crate::match_info::log_instant(line), is_mine);
        }
        if let Some(player) = payload.strip_prefix("SHUFFLE_DECK PlayerID=") {
            if let Some(pid @ (1 | 2)) = player.split_whitespace().next().and_then(|v| v.parse().ok()) {
                tracker.shuffled(pid);
                return true;
            }
            return false;
        }

        if let Some(rest) = payload.strip_prefix("GameEntity EntityID=") {
            if let Ok(id) = rest.trim().parse::<i32>() {
                tracker.game_entity_id = id;
                self.current_target = ParseTarget::GameEntity;
                return true;
            }
        }

        if payload.starts_with("Player EntityID=") {
            if let Some((eid, pid)) = parse_player_header(payload) {
                tracker.player_by_entity.insert(eid, pid);
                let meta = tracker.players.entry(pid).or_insert_with(|| PlayerMeta {
                    entity_id: eid,
                    player_id: pid,
                    ..Default::default()
                });
                meta.entity_id = eid;
                meta.player_id = pid;
                self.current_target = ParseTarget::Player(pid);
                return true;
            }
        }

        if payload.starts_with("FULL_ENTITY") {
            if let Some((eid, card_id)) = parse_full_entity(payload) {
                let ent = tracker.entities.entry(eid).or_insert_with(|| Entity {
                    id: eid,
                    drawn_turn: tracker.turn,
                    ..Default::default()
                });
                if !card_id.is_empty() {
                    ent.deck.hidden = false;
                    ent.card_id = card_id.clone();
                    ent.enrich_from_db(db);
                    tracker.opponent.reveal(ent);
                    count_summon(ent, &mut tracker.counts, db);
                }
                self.current_target = ParseTarget::Entity(eid);
                return true;
            }
        }

        if payload.starts_with("CHANGE_ENTITY") {
            if let Some((eid, id)) = parse_show_entity(payload) {
                if let Some(e) = tracker.entities.get_mut(&eid) {
                    if !e.trace.changed {
                        e.deck.original.clone_from(&e.card_id);
                    }
                    e.deck.transformed = e.zone == "DECK";
                    e.deck.inferred.clear();
                    e.deck.casts = false;
                    e.deck.plague = false;
                    e.deck.hidden = false;
                    if e.zone == "HAND" && !e.deck.hidden && !e.card_id.is_empty() && e.card_id != id {
                        e.trace.prior_faces.push(if e.name.is_empty() {
                            e.card_id.clone()
                        } else {
                            e.name.clone()
                        });
                    }
                    e.trace.changed = true;
                    e.trace.coin = false;
                    e.trace.adjustments = Default::default();
                    e.card_id = id;
                    e.name.clear();
                    e.card_type.clear();
                    e.card_class.clear();
                    e.rarity.clear();
                    e.text.clear();
                    e.cost = 0;
                    e.attack = 0;
                    e.health = 0;
                    e.has_base_stats = false;
                    e.base_cost = 0;
                    e.base_attack = 0;
                    e.base_health = 0;
                    e.enrich_from_db(db);
                    self.current_target = ParseTarget::Entity(eid);
                    return true;
                }
            }
        }
        if payload.starts_with("SHOW_ENTITY") {
            if let Some((eid, card_id)) = parse_show_entity(payload) {
                let ent = tracker.entities.entry(eid).or_insert_with(|| Entity {
                    id: eid,
                    drawn_turn: tracker.turn,
                    ..Default::default()
                });
                if !card_id.is_empty() {
                    ent.deck.hidden = false;
                    ent.card_id = card_id;
                    ent.enrich_from_db(db);
                    tracker.opponent.reveal(ent);
                    count_summon(ent, &mut tracker.counts, db);
                    // 对方出牌的 PLAY 块往往只有实体号，稍后才公开 CardID。
                    if let Some(owner) = tracker.unseen_plays.remove(&eid) {
                        tracker.counts.entry(owner).or_default().play(ent, db);
                    }
                }
                self.current_target = ParseTarget::Entity(eid);
                return true;
            }
        }

        if payload.starts_with("HIDE_ENTITY") {
            if let Some(eid) = extract_entity_id(payload) {
                if let Some((_, zone)) = payload.rsplit_once(" tag=ZONE value=") {
                    if zone.trim() == "DECK" {
                        recover_public_card(eid, payload, tracker, db);
                    }
                    apply_entity_tag(eid, "ZONE", zone.trim(), tracker, db, self.effect());
                    if zone.trim() == "DECK" {
                        if let Some(e) = tracker.entities.get_mut(&eid) {
                            e.deck.hidden = true;
                        }
                    }
                }
                return true;
            }
        }

        if payload.starts_with("BLOCK_START") {
            let actor = payload
                .split(" Effect")
                .next()
                .unwrap_or(payload)
                .split(" Target=")
                .next()
                .unwrap();
            let effect = if actor.contains("BlockType=POWER ") || actor.contains("BlockType=TRIGGER ") {
                extract_entity_id(actor).unwrap_or(0)
            } else {
                0
            };
            self.blocks.push(effect);
            tracker.secret_checks.depth = self.blocks.len();
            if effect > 0 && !tracker.entities.contains_key(&effect) {
                recover_public_card(effect, actor, tracker, db);
            }
            if payload.contains("TriggerKeyword=CASTS_WHEN_DRAWN") {
                tracker.cast_on_draw(effect, db);
            }
            if let Some(src) = tracker.entities.get(&effect) {
                tracker.deck_order.reorder(src, tracker.local_player_id);
            }
            if payload.contains("BlockType=PLAY ") {
                if let Some(eid) = extract_entity_id(payload) {
                    if let Some(ent) = tracker.entities.get(&eid).cloned() {
                        // 只看动作来源。目标也可能有 zone=HAND，英雄技能同样会产生 PLAY 块。
                        let source = payload
                            .split(" Effect")
                            .next()
                            .unwrap_or(payload)
                            .split(" Target=")
                            .next()
                            .unwrap_or(payload);
                        let from_hand = if source.contains(" zone=") {
                            source.contains(" zone=HAND ")
                        } else {
                            ent.zone == "HAND"
                        };
                        if from_hand && matches!(ent.controller, 1 | 2) && ent.card_type != "HERO_POWER" {
                            let played = tracker.entities.get_mut(&eid).unwrap();
                            played.deck.played = true;
                            played.entry.played_turn = Some(tracker.turn);
                            tracker.opponent.play(&ent);
                            if ent.card_id.is_empty() {
                                tracker.unseen_plays.insert(eid, ent.controller);
                            } else {
                                tracker.counts.entry(ent.controller).or_default().play(&ent, db);
                            }
                        }
                        if ent.controller == tracker.local_player_id
                            && from_hand
                            && ent.card_type != "HERO_POWER"
                        {
                            tracker.record_local_card_played(&ent);
                            tracker.secret_play(&ent, payload);
                        }
                    }
                }
            } else if payload.contains("BlockType=POWER ") || payload.contains("BlockType=TRIGGER ") {
                if let Some(e) = extract_entity_id(payload.split(" Effect").next().unwrap_or(payload))
                    .and_then(|id| tracker.entities.get(&id))
                {
                    if matches!(e.controller, 1 | 2) && e.card_id.starts_with("BE_013t") {
                        tracker
                            .counts
                            .entry(e.controller)
                            .or_default()
                            .ability(&e.card_id);
                    }
                }
            } else if payload.contains("BlockType=ATTACK") {
                if let Some((src, dst)) = payload.split_once("Target=") {
                    let attacker = extract_entity_id(src).and_then(|id| tracker.entities.get(&id));
                    let target = extract_entity_id(dst).and_then(|id| tracker.entities.get(&id));
                    if let (Some(a), Some(t)) = (attacker, target) {
                        if a.controller == tracker.local_player_id
                            && t.controller == 3 - a.controller
                            && matches!(t.card_type.as_str(), "MINION" | "HERO")
                        {
                            tracker.check_secrets(Event::Attack {
                                hero: t.card_type == "HERO",
                                minion: a.card_type == "MINION",
                                shield: t.divine_shield,
                            });
                        }
                    }
                }
            }
            return true;
        }

        if payload.starts_with("BLOCK_END") {
            if let Some(id) = self.blocks.pop() {
                tracker.deck_order.end_effect(id);
                tracker.secret_checks.depth = self.blocks.len();
                tracker.settle_secrets();
            }
            return true;
        }

        if payload.starts_with("TAG_CHANGE") {
            return self.parse_tag_change(payload, tracker, db);
        }

        false
    }

    fn effect(&self) -> i32 {
        self.blocks.last().copied().unwrap_or_default()
    }
    fn parse_game_meta(&self, payload: &str, tracker: &mut GameTracker) -> bool {
        if let Some(rest) = payload.strip_prefix("GameType=") {
            let gt = rest.trim();
            tracker.timing.game_type = gt.to_owned();
            tracker.opponent.underground = gt == "GT_UNDERGROUND_ARENA";
            tracker.opponent.ranked = gt == "GT_RANKED";
            match gt {
                "GT_ARENA" | "GT_UNDERGROUND_ARENA" => {
                    tracker.mode = GameMode::ArenaMatch;
                    tracker.mode_detail = "竞技场实战对局".to_string();
                }
                "GT_BATTLEGROUNDS" | "GT_BATTLEGROUNDS_FRIENDLY" => {
                    tracker.mode = GameMode::Battlegrounds;
                    tracker.mode_detail = "酒馆战棋".to_string();
                }
                "GT_BATTLEGROUNDS_DUO" | "GT_BATTLEGROUNDS_DUO_FRIENDLY" => {
                    tracker.mode = GameMode::Battlegrounds;
                    tracker.mode_detail = "酒馆战棋双打".to_string();
                }
                "GT_RANKED" => {
                    tracker.mode = GameMode::Constructed;
                    tracker.mode_detail = "天梯排名对战".to_string();
                }
                "GT_CASUAL" => {
                    tracker.mode = GameMode::Constructed;
                    tracker.mode_detail = "休闲模式对战".to_string();
                }
                "GT_TAVERNBRAWL" => {
                    tracker.mode = GameMode::Constructed;
                    tracker.mode_detail = "乱斗模式".to_string();
                }
                "GT_VS_FRIEND" => {
                    tracker.mode = GameMode::Constructed;
                    tracker.mode_detail = "好友切磋".to_string();
                }
                "GT_VS_AI" => {
                    tracker.mode = GameMode::Constructed;
                    tracker.mode_detail = "练习 / 冒险模式".to_string();
                }
                _ => {}
            }
            return true;
        }

        if let Some(rest) = payload.strip_prefix("FormatType=") {
            tracker.opponent.format = rest.trim().to_string();
            let ft = match rest.trim() {
                "FT_STANDARD" => "标准",
                "FT_WILD" => "狂野",
                "FT_CLASSIC" => "经典",
                "FT_TWIST" => "幻变",
                _ => "",
            };
            if !ft.is_empty() && tracker.mode == GameMode::Constructed {
                tracker.mode_detail = format!("{} · {}", ft, tracker.mode_detail);
            }
            return true;
        }

        static PLAYER_NAME_RE: OnceLock<Regex> = OnceLock::new();
        let re = PLAYER_NAME_RE.get_or_init(|| Regex::new(r"PlayerID=(\d+),\s*PlayerName=(.+)$").unwrap());
        if let Some(cap) = re.captures(payload) {
            if let Ok(pid) = cap[1].parse::<i32>() {
                let name = cap[2].trim().to_string();
                if !name.eq_ignore_ascii_case("UNKNOWN HUMAN PLAYER") {
                    tracker.player_by_name.insert(name.clone(), pid);
                    // 开局时只有本地玩家名字会立刻明文显示，据此自动锁定本地玩家 ID
                    if !tracker.local_hand_confirmed
                        && tracker.players.values().any(|p| {
                            p.player_id != pid && (p.name.is_empty() || p.name == "UNKNOWN HUMAN PLAYER")
                        })
                    {
                        tracker.local_player_id = pid;
                    }
                }
                let meta = tracker.players.entry(pid).or_insert_with(|| PlayerMeta {
                    player_id: pid,
                    ..Default::default()
                });
                meta.name = name;
                return true;
            }
        }
        false
    }

    fn apply_sub_tag(&self, tag: &str, val: &str, tracker: &mut GameTracker, db: &CardDb) {
        match self.current_target {
            ParseTarget::GameEntity => apply_game_tag(tag, val, tracker),
            ParseTarget::Player(pid) => apply_player_tag(pid, tag, val, tracker),
            ParseTarget::Entity(eid) => apply_entity_tag(eid, tag, val, tracker, db, self.effect()),
            ParseTarget::None => {}
        }
    }

    fn parse_tag_change(&mut self, payload: &str, tracker: &mut GameTracker, db: &CardDb) -> bool {
        let last_affected = self.last_affected.take();
        // 格式：TAG_CHANGE Entity=... tag=XXX value=YYY
        let Some(tag_pos) = payload.rfind(" tag=") else {
            return false;
        };
        let entity_part = payload["TAG_CHANGE".len()..tag_pos].trim();
        let entity_raw = entity_part.strip_prefix("Entity=").unwrap_or(entity_part).trim();
        let tag_val_part = payload[tag_pos + 1..].trim();
        let Some((tag, val)) = parse_tag_value(tag_val_part) else {
            return false;
        };

        if entity_raw == "GameEntity" || entity_raw == tracker.game_entity_id.to_string() {
            apply_game_tag(tag, val, tracker);
            return true;
        }

        // 先匹配玩家名或玩家实体 ID；若对手战网名在开局留牌时才出现，自动补绑至 UNKNOWN HUMAN PLAYER
        if let Some(&pid) = tracker.player_by_name.get(entity_raw) {
            apply_player_tag(pid, tag, val, tracker);
            return true;
        }
        if !entity_raw.starts_with('[') && entity_raw.contains('#') {
            if let Some(unknown_pid) = tracker
                .players
                .values()
                .find(|p| p.name.is_empty() || p.name.eq_ignore_ascii_case("UNKNOWN HUMAN PLAYER"))
                .map(|p| p.player_id)
            {
                tracker.player_by_name.insert(entity_raw.to_string(), unknown_pid);
                if let Some(meta) = tracker.players.get_mut(&unknown_pid) {
                    meta.name = entity_raw.to_string();
                }
                apply_player_tag(unknown_pid, tag, val, tracker);
                return true;
            }
        }
        if !tracker.secret_candidates.is_empty() && !self.blocks.is_empty() {
            if let Some(id) = entity_raw.parse().ok().or_else(|| extract_entity_id(entity_raw)) {
                if tag == "LAST_AFFECTED_BY" {
                    self.last_affected = val.parse().ok().map(|source| (id, source));
                } else if let Some((target, source)) = last_affected {
                    if target == id && matches!(tag, "DAMAGE" | "ARMOR") {
                        let hit = tracker.entities.get(&target).is_some_and(|e| {
                            e.controller == 3 - tracker.local_player_id
                                && e.zone == "PLAY"
                                && val.parse::<i32>().is_ok_and(|n| {
                                    if tag == "DAMAGE" {
                                        n - e.damage >= 3
                                    } else {
                                        e.armor - n >= 3
                                    }
                                })
                        });
                        if hit
                            && tracker.entities.get(&source).is_some_and(|e| {
                                e.controller == tracker.local_player_id
                                    && e.card_type == "MINION"
                                    && e.zone == "PLAY"
                            })
                        {
                            tracker.check_secrets(Event::HeavyHit(source));
                        }
                    }
                }
            }
        }
        if let Ok(num_id) = entity_raw.parse::<i32>() {
            if let Some(&pid) = tracker.player_by_entity.get(&num_id) {
                apply_player_tag(pid, tag, val, tracker);
                return true;
            }
            apply_entity_tag(num_id, tag, val, tracker, db, self.effect());
            return true;
        }

        if let Some(eid) = extract_entity_id(entity_raw) {
            if let Some(&pid) = tracker.player_by_entity.get(&eid) {
                apply_player_tag(pid, tag, val, tracker);
                return true;
            }
            if tag == "ZONE" && val == "DECK" {
                recover_public_card(eid, entity_raw, tracker, db);
            }
            apply_entity_tag(eid, tag, val, tracker, db, self.effect());
            return true;
        }

        false
    }
}

// 断线重连或从日志中间恢复时，有时只剩动作里的公开实体描述。
// 描述中的 zone 可能已过时，只补全缺失字段，不覆盖已跟踪的区域。
fn recover_public_card(eid: i32, raw: &str, tracker: &mut GameTracker, db: &CardDb) {
    let Some((_, tail)) = raw.split_once(" cardId=") else {
        return;
    };
    let Some((cid, player)) = tail.split_once(" player=") else {
        return;
    };
    let Some(owner @ (1 | 2)) = player.split(']').next().and_then(|v| v.parse().ok()) else {
        return;
    };
    let e = tracker.entities.entry(eid).or_insert_with(|| Entity {
        id: eid,
        ..Default::default()
    });
    if e.controller == 0 {
        e.controller = owner;
    }
    if e.zone.is_empty() {
        if let Some(zone) = raw
            .split_once(" zone=")
            .and_then(|(_, tail)| tail.split_whitespace().next())
        {
            if matches!(zone, "HAND" | "PLAY" | "SECRET" | "GRAVEYARD" | "SETASIDE") {
                e.zone = zone.into();
            }
        }
    }
    if !cid.is_empty() && e.card_id.is_empty() && !e.trace.changed {
        e.card_id = cid.into();
        e.enrich_from_db(db);
    }
}

fn apply_game_tag(tag: &str, val: &str, tracker: &mut GameTracker) {
    match tag {
        "TURN" => {
            if let Ok(t) = val.parse::<i32>() {
                if tracker.turn != t {
                    tracker.secret_checks.damaged = false;
                }
                tracker.turn = t;
            }
        }
        "STEP" => {
            let prev = tracker.step.clone();
            tracker.step = val.to_string();
            if prev != val {
                let active = tracker
                    .players
                    .values()
                    .find(|p| p.current_player)
                    .map(|p| p.player_id);
                if val == "MAIN_READY" {
                    if let Some(pid) = active {
                        tracker
                            .counts
                            .entry(pid)
                            .or_default()
                            .progress
                            .begin_turn(tracker.turn);
                    }
                }
                match val {
                    "MAIN_START" if active == Some(3 - tracker.local_player_id) => {
                        tracker.check_secrets(Event::TurnStart)
                    }
                    "MAIN_CLEANUP" if active == Some(tracker.local_player_id) => {
                        tracker.check_secrets(Event::TurnEnd)
                    }
                    _ => {}
                }
            }
            // 战棋战斗阶段进入或结束时自动快照当前对手阵容
            if tracker.mode == GameMode::Battlegrounds
                && (val == "MAIN_COMBAT" || (prev == "MAIN_COMBAT" && val == "MAIN_ACTION"))
            {
                tracker.snapshot_bg_opponent();
            }
        }
        "STATE" if val == "COMPLETE" => {
            let won = tracker
                .players
                .get(&tracker.local_player_id)
                .map(|p| p.playstate == "WON")
                .unwrap_or(false);
            tracker.record_match_finished(won);
            if matches!(
                tracker.mode,
                GameMode::Constructed | GameMode::ArenaMatch | GameMode::Battlegrounds
            ) {
                tracker.mode = GameMode::Idle;
                tracker.mode_detail = "对局结束".into();
            }
        }
        _ => {}
    }
}

fn apply_player_tag(pid: i32, tag: &str, val: &str, tracker: &mut GameTracker) {
    if let Ok(value) = val.parse::<i32>() {
        let c = tracker.counts.entry(pid).or_default();
        let event = match tag {
            "NUM_CARDS_PLAYED_THIS_TURN" if value == 3 && c.cards_turn < 3 => Some(Event::ThirdPlay),
            "NUM_CARDS_DRAWN_THIS_TURN" if value == 2 && c.drew_turn < 2 => Some(Event::SecondDraw),
            "NUM_TIMES_HERO_POWER_USED_THIS_GAME" if value > c.powers => Some(Event::HeroPower),
            _ => None,
        };
        c.tag(tag, value);
        if pid == tracker.local_player_id && tracker.step.starts_with("MAIN_") {
            if let Some(event) = event {
                tracker.check_secrets(event);
            }
        }
    }
    let meta = tracker.players.entry(pid).or_insert_with(|| PlayerMeta {
        player_id: pid,
        ..Default::default()
    });
    match tag {
        "FIRST_PLAYER" if val == "1" => tracker.opponent.first_player = pid,
        "HERO_ENTITY" => {
            if let Ok(v) = val.parse::<i32>() {
                meta.hero_entity_id = v;
            }
        }
        "RESOURCES" => {
            if let Ok(v) = val.parse::<i32>() {
                meta.resources = v;
            }
        }
        "MAXRESOURCES" => {
            if let Ok(v) = val.parse::<i32>() {
                meta.max_resources = v;
            }
        }
        "RESOURCES_USED" => {
            if let Ok(v) = val.parse::<i32>() {
                let before = meta.available();
                meta.resources_used = v;
                if pid == tracker.local_player_id
                    && meta.current_player
                    && before > 0
                    && meta.available() == 0
                    && v > 0
                    && tracker.step == "MAIN_ACTION"
                {
                    tracker.check_secrets(Event::AllMana);
                }
            }
        }
        "OVERLOAD_LOCKED" => meta.locked = val.parse::<i32>().unwrap_or(0).max(0),
        "TEMP_RESOURCES" => {
            if let Ok(v) = val.parse::<i32>() {
                meta.temp_resources = v;
            }
        }
        "MULLIGAN_STATE"
            if pid == tracker.local_player_id && matches!(val, "DEALING" | "WAITING" | "DONE") =>
        {
            tracker.mulligan_submitted = true;
        }
        "CURRENT_PLAYER" => {
            meta.current_player = val == "1";
        }
        "PLAYER_TECH_LEVEL" => {
            if let Ok(v) = val.parse::<i32>() {
                meta.tech_level = v;
            }
        }
        "PLAYER_TRIPLES" => {
            if let Ok(v) = val.parse::<i32>() {
                meta.triples = v;
            }
        }
        "PLAYSTATE" => {
            meta.playstate = val.to_string();
            if pid == tracker.local_player_id && (val == "WON" || val == "LOST" || val == "TIED") {
                tracker.record_match_finished(val == "WON");
            }
        }
        _ => {}
    }
}

// ZONE、CONTROLLER 和 SHOW_ENTITY 的先后不固定，同一次入场只记一次。
fn count_summon(
    ent: &mut Entity,
    counts: &mut std::collections::HashMap<i32, crate::counters::Counters>,
    db: &CardDb,
) {
    if ent.zone == "PLAY"
        && !ent.entry.summon_counted
        && ent.card_type == "MINION"
        && matches!(ent.controller, 1 | 2)
        && !ent.card_id.is_empty()
        && ent.entry.sequence > 0
    {
        ent.entry.summon_counted = true;
        counts
            .entry(ent.controller)
            .or_default()
            .progress
            .summoned(ent, db);
    }
}

fn apply_entity_tag(eid: i32, tag: &str, val: &str, tracker: &mut GameTracker, db: &CardDb, effect: i32) {
    let turn = tracker.turn;
    let opening = turn <= 1 && !tracker.step.starts_with("MAIN_");
    if tag == "ZONE" && !opening && matches!(val, "GRAVEYARD" | "REMOVEDFROMGAME" | "PLAY" | "SECRET") {
        tracker.record_exit(eid, val, effect, db);
    }
    let creation = if tag == "ZONE" && val == "DECK" && effect > 0 {
        tracker
            .entities
            .get(&effect)
            .and_then(|e| crate::deck_order::fixed_creation(e, tracker.local_player_id))
    } else {
        None
    };
    let ent = tracker.entities.entry(eid).or_insert_with(|| Entity {
        id: eid,
        drawn_turn: turn,
        ..Default::default()
    });
    let prev_zone = ent.zone.clone();
    let enemy = ent.controller == 3 - tracker.local_player_id;
    let death =
        enemy && tag == "ZONE" && prev_zone == "PLAY" && val == "GRAVEYARD" && ent.card_type == "MINION";
    let played_last_turn = ent.entry.played_turn == Some(turn - 1);
    let hurt = enemy
        && ent.card_type == "HERO"
        && tracker.step.starts_with("MAIN_")
        && val
            .parse::<i32>()
            .is_ok_and(|n| tag == "DAMAGE" && n > ent.damage || tag == "ARMOR" && n < ent.armor);
    let prev_controller = ent.controller;
    let prev_creator = ent.created_by;

    match tag {
        "CONTROLLER" => {
            if let Ok(v) = val.parse::<i32>() {
                ent.controller = v;
                if ent.zone == "DECK" && opening && ent.trace.original_owner == 0 && !ent.trace.generated {
                    ent.trace.original_owner = v;
                }
                if ent.trace.original_owner > 0 && v > 0 && ent.trace.original_owner != v {
                    ent.stolen = true;
                }
            }
        }
        "ZONE" => {
            ent.zone = val.to_string();
            if prev_zone != val {
                if prev_zone == "PLAY" {
                    ent.entry.played_turn = None;
                    ent.entry.summon_counted = false;
                    if val == "GRAVEYARD" && ent.card_type == "MINION" && matches!(ent.controller, 1 | 2) {
                        tracker
                            .counts
                            .entry(ent.controller)
                            .or_default()
                            .progress
                            .died(ent);
                    }
                }
                if matches!(val, "PLAY" | "SECRET") {
                    tracker.timing.sequence += 1;
                    ent.entry.sequence = tracker.timing.sequence;
                    ent.entry.turn = (turn + 1) / 2;
                }
                if val == "DECK" {
                    ent.deck.burned = false;
                    if prev_zone.is_empty() && opening {
                        ent.trace.original_owner = ent.controller;
                    }
                    ent.deck.source = effect;
                    ent.deck.position = None;
                    ent.deck.entered = (turn + 1) / 2;
                    ent.deck.triggered = false;
                    ent.deck.returned =
                        !opening && matches!(prev_zone.as_str(), "HAND" | "PLAY" | "GRAVEYARD" | "SECRET");
                    ent.deck.traded = prev_zone == "HAND" && ent.deck.trading;
                    if prev_zone.is_empty() && effect > 0 && !opening {
                        ent.trace.generated = true;
                    }
                    if !prev_zone.is_empty() && ent.controller != tracker.local_player_id {
                        ent.deck.hidden = true;
                        let changed = ent.trace.changed;
                        ent.trace = crate::opponent::Trace {
                            changed,
                            original_owner: ent.trace.original_owner,
                            generated: ent.trace.generated || ent.created_by > 0 || ent.trace.copy > 0,
                            ..Default::default()
                        };
                        ent.created_by = 0;
                    }
                    ent.trace.affected = 0;
                }
                if val == "HAND" {
                    ent.deck.played = false;
                    ent.deck.discarded = false;
                    // 牌库中曾经公开过的身份不能带到对手的暗抽。再次 SHOW 会取消 hidden。
                    if prev_zone == "DECK" && ent.deck.hidden && ent.controller != tracker.local_player_id {
                        ent.card_id.clear();
                        ent.name.clear();
                        ent.text.clear();
                        ent.card_type.clear();
                        ent.card_class.clear();
                        ent.cost = 0;
                        ent.created_by = 0;
                        ent.trace.copy = 0;
                    }
                    ent.drawn_turn = if opening { 0 } else { turn };
                    let t = &mut ent.trace;
                    t.replaced = opening && tracker.step == "BEGIN_MULLIGAN" && prev_zone == "DECK";
                    t.returned = matches!(prev_zone.as_str(), "PLAY" | "GRAVEYARD");
                    t.from_deck = prev_zone == "DECK";
                    t.from = if opening {
                        0
                    } else if t.affected > 0 {
                        t.affected
                    } else {
                        effect
                    };
                    t.generated |= !opening && !t.returned && !t.from_deck && t.from > 0;
                    t.affected = 0;
                    t.adjustments = Default::default();
                } else if prev_zone == "HAND" {
                    ent.trace.affected = 0;
                }
            }
        }
        "ZONE_POSITION" => {
            if let Ok(v) = val.parse::<i32>() {
                ent.zone_pos = v;
                if v == 5
                    && tracker.turn <= 1
                    && tracker.step.is_empty()
                    && ent.zone == "HAND"
                    && !ent.trace.from_deck
                    && tracker.opponent.first_player > 0
                    && ent.controller > 0
                    && ent.controller != tracker.opponent.first_player
                    && ent.card_id.is_empty()
                {
                    ent.trace.coin = true;
                }
            }
        }
        "ATTACHED" => ent.entry.attached = val.parse().unwrap_or_default(),
        "COST_BLOOD" | "2196" => ent.entry.runes[0] = val.parse::<u8>().unwrap_or(0).min(3),
        "COST_FROST" | "2197" => ent.entry.runes[1] = val.parse::<u8>().unwrap_or(0).min(3),
        "COST_UNHOLY" | "2198" => ent.entry.runes[2] = val.parse::<u8>().unwrap_or(0).min(3),
        "CARDTYPE" => ent.card_type = val.to_string(),
        "CLASS" => ent.card_class = val.to_string(),
        "COST" => {
            if let Ok(v) = val.parse::<i32>() {
                ent.cost = v;
            }
        }
        "ATK" => {
            if let Ok(v) = val.parse::<i32>() {
                ent.attack = v;
            }
        }
        "HEALTH" => {
            if let Ok(v) = val.parse::<i32>() {
                ent.health = v;
            }
        }
        "DAMAGE" => {
            if let Ok(v) = val.parse::<i32>() {
                ent.damage = v;
            }
        }
        "ARMOR" => {
            if let Ok(v) = val.parse::<i32>() {
                ent.armor = v;
            }
        }
        "DURABILITY" => {
            if let Ok(v) = val.parse::<i32>() {
                ent.durability = v;
            }
        }
        "TAUNT" => ent.taunt = val == "1",
        "DIVINE_SHIELD" => ent.divine_shield = val == "1",
        "WINDFURY" => ent.windfury = val == "1",
        "CHARGE" => ent.charge = val == "1",
        "RUSH" => ent.rush = val == "1",
        "LIFESTEAL" => ent.lifesteal = val == "1",
        "POISONOUS" => ent.poisonous = val == "1",
        "REBORN" => ent.reborn = val == "1",
        "STEALTH" => ent.stealth = val == "1",
        "IMMUNE" | "CANT_BE_DAMAGED" => ent.immune = val == "1",
        "ELUSIVE" | "CANT_BE_TARGETED_BY_SPELLS" => ent.elusive = val == "1",
        "CANT_BE_TARGETED_BY_BATTLECRIES" => ent.untargetable = val == "1",
        "DORMANT" => ent.dormant = val != "0",
        "FROZEN" => ent.frozen = val == "1",
        "EXHAUSTED" => ent.exhausted = val == "1",
        "CANT_ATTACK" => ent.cant_attack = val == "1",
        "NUM_ATTACKS_THIS_TURN" => {
            if let Ok(v) = val.parse::<i32>() {
                ent.num_attacks_this_turn = v;
            }
        }
        "SPELLPOWER" => {
            if let Ok(v) = val.parse::<i32>() {
                ent.spell_power = v;
            }
        }
        "TECH_LEVEL" => {
            if let Ok(v) = val.parse::<i32>() {
                ent.tech_level = v;
            }
        }
        "CARDRACE" => ent.race = val.to_string(),
        "BATTLECRY" => ent.battlecry = val == "1",
        "DEATHRATTLE" => ent.deathrattle = val == "1",
        "DREDGE" => ent.dredge = val == "1",
        "CASTS_WHEN_DRAWN" => ent.deck.casts = val == "1",
        "IS_USING_TRADE_OPTION" => ent.deck.trading = val == "1",
        "2899" | "PLAGUE" => ent.deck.plague = val == "1",
        "SECRET" => ent.secret = val == "1",
        "QUEST" | "SIDE_QUEST" | "OBJECTIVE" if val == "1" => ent.entry.objective = true,
        "QUEST_PROGRESS_TOTAL" => {
            ent.entry.goal = val.parse().unwrap_or(0);
            if ent.entry.goal > 0 {
                ent.entry.objective = true;
            }
        }
        "QUEST_PROGRESS" => ent.entry.progress = val.parse().unwrap_or(0),
        "DISCARDED" | "WAS_DISCARDED" if val == "1" => {
            ent.deck.discarded = true;
            if matches!(ent.zone.as_str(), "GRAVEYARD" | "REMOVEDFROMGAME") {
                tracker.deck_events.verify_exit(eid, false);
            }
        }
        "COPIED_FROM_ENTITY_ID" => ent.trace.copy = val.parse().unwrap_or_default(),
        "LAST_AFFECTED_BY" => ent.trace.affected = val.parse().unwrap_or_default(),
        "COUNTERED" => {
            ent.countered = val != "0";
            if ent.countered {
                tracker.opponent.mark_countered(eid);
            }
        }
        "FORGED" => ent.trace.forged = val != "0",
        "CREATOR" | "DISPLAYED_CREATOR" => {
            if let Ok(v) = val.parse::<i32>() {
                if v > 0 {
                    ent.created_by = v;
                    ent.trace.generated = true;
                }
            }
        }
        _ => {}
    }

    if matches!(tag, "ZONE" | "CONTROLLER" | "CARDTYPE" | "CARDRACE" | "CLASS") {
        if ent.card_type == "HERO" && !ent.card_class.is_empty() && matches!(ent.controller, 1 | 2) {
            tracker
                .counts
                .entry(ent.controller)
                .or_default()
                .hero_class
                .clone_from(&ent.card_class);
        }
        count_summon(ent, &mut tracker.counts, db);
    }
    if ent.zone == "HAND" {
        if let Some(i) = ["COST", "ATK", "HEALTH"].iter().position(|k| *k == tag) {
            if let Ok(v) = val.parse() {
                ent.trace.adjustments[i] = Some(v);
            }
        }
    }
    // 明牌从牌库进入起手时确认视角。此后揭示对方牌库或手牌不能切换视角。
    if !tracker.local_hand_confirmed
        && tag == "ZONE"
        && prev_zone == "DECK"
        && val == "HAND"
        && opening
        && !ent.card_id.is_empty()
        && matches!(ent.controller, 1 | 2)
    {
        tracker.local_player_id = ent.controller;
        tracker.local_hand_confirmed = true;
    }

    // 若对手刚刚打出一张奥秘进入 SECRET 区，自动初始化可能奥秘候选列表
    let relevant = matches!(
        tag,
        "ZONE"
            | "CONTROLLER"
            | "CLASS"
            | "SECRET"
            | "QUEST"
            | "SIDE_QUEST"
            | "OBJECTIVE"
            | "QUEST_PROGRESS_TOTAL"
    );
    let is_enemy_secret =
        ent.zone == "SECRET" && ent.controller == 3 - tracker.local_player_id && !ent.entry.objective;
    if relevant && !is_enemy_secret {
        tracker.secret_candidates.remove(&eid);
    }
    let should_register_secret = relevant
        && is_enemy_secret
        && tracker
            .secret_candidates
            .get(&eid)
            .is_none_or(|s| !ent.card_class.is_empty() && s.class_id != ent.card_class);
    let secret_class = ent.card_class.clone();
    let secret_controller = ent.controller;
    let traded = tag == "ZONE" && val == "DECK" && prev_zone == "HAND" && ent.deck.traded;

    if tag == "ZONE"
        && prev_zone != "DECK"
        && val == "DECK"
        && (ent.controller == 0 || ent.controller == tracker.local_player_id)
    {
        // 发现后置顶、沉底的牌可能以另一实体入库，先读到空 CardID。
        if let Some(cid) = tracker.deck_order.discovered(effect).or(creation) {
            if ent.card_id.is_empty() {
                ent.card_id = cid;
                ent.enrich_from_db(db);
            }
            ent.trace.generated = true;
        }
    }
    if tag == "ZONE" && prev_zone == "DECK" && val != "DECK"
        || tag == "CONTROLLER" && ent.controller != tracker.local_player_id
    {
        tracker.deck_order.remove(eid);
    } else if ent.zone == "DECK"
        && (tag == "ZONE" || (prev_creator == 0 && ent.created_by > 0 && effect == ent.created_by))
        && (ent.controller == 0 || ent.controller == tracker.local_player_id)
    {
        let actor = if tag == "ZONE" { effect } else { ent.created_by };
        if let Some(src) = tracker.entities.get(&actor) {
            tracker.deck_order.placed(
                eid,
                src,
                prev_zone != "DECK" || tag != "ZONE",
                tracker.local_player_id,
            );
        }
    }

    // 交易的 DECK_ACTION 不一定伴随 SHUFFLE_DECK，保留牌名，放弃旧位置。
    if traded && !tracker.keep_trade_order {
        tracker.shuffled(secret_controller);
    }
    if matches!(
        tag,
        "ZONE" | "CONTROLLER" | "CREATOR" | "DISPLAYED_CREATOR" | "COPIED_FROM_ENTITY_ID"
    ) {
        let entered = tag == "ZONE" && prev_zone != "DECK" || tag == "CONTROLLER" && prev_controller == 0;
        tracker.resolve_insert(eid, entered);
    }
    if death {
        tracker.check_secrets(Event::Death(played_last_turn));
    }
    if hurt {
        tracker.check_secrets(Event::HeroDamage);
    }
    if should_register_secret {
        let cls = if !secret_class.is_empty() {
            secret_class
        } else {
            tracker
                .players
                .get(&secret_controller)
                .and_then(|p| tracker.entities.get(&p.hero_entity_id))
                .map(|h| h.card_class.clone())
                .unwrap_or_else(|| "MAGE".to_string())
        };
        tracker.on_opponent_secret_played(eid, &cls, db);
    }
}

fn parse_tag_value(s: &str) -> Option<(&str, &str)> {
    let rest = s.strip_prefix("tag=")?;
    let (tag, val_part) = rest.split_once(" value=")?;
    Some((tag.trim(), val_part.trim()))
}

fn parse_player_header(payload: &str) -> Option<(i32, i32)> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"Player EntityID=(\d+)\s+PlayerID=(\d+)").unwrap());
    let cap = re.captures(payload)?;
    Some((cap[1].parse().ok()?, cap[2].parse().ok()?))
}

fn parse_full_entity(payload: &str) -> Option<(i32, String)> {
    static CREATE_RE: OnceLock<Regex> = OnceLock::new();
    let create_re = CREATE_RE.get_or_init(|| Regex::new(r"Creating ID=(\d+)\s+CardID=(\S*)").unwrap());
    if let Some(cap) = create_re.captures(payload) {
        return Some((cap[1].parse().ok()?, cap[2].trim().to_string()));
    }
    let eid = extract_entity_id(payload)?;
    let card_id = extract_card_id(payload).unwrap_or_default();
    Some((eid, card_id))
}

fn parse_show_entity(payload: &str) -> Option<(i32, String)> {
    let eid = extract_entity_id(payload)?;
    let card_id = extract_card_id(payload).unwrap_or_default();
    Some((eid, card_id))
}

pub(crate) fn extract_entity_id(s: &str) -> Option<i32> {
    if let Ok(id) = s.trim().parse::<i32>() {
        return Some(id);
    }
    static ID_RE: OnceLock<Regex> = OnceLock::new();
    let re = ID_RE.get_or_init(|| Regex::new(r"\b(?:id|Entity)=(\d+)").unwrap());
    re.captures(s).and_then(|c| c[1].parse::<i32>().ok())
}

fn extract_card_id(s: &str) -> Option<String> {
    static CID_RE: OnceLock<Regex> = OnceLock::new();
    let re = CID_RE.get_or_init(|| Regex::new(r"CardID=([A-Za-z0-9_]+)").unwrap());
    re.captures(s).map(|c| c[1].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_power_parser_full_match_flow() {
        let tmp = std::env::temp_dir().join("hearthledger_power_test");
        let _ = fs::remove_dir_all(&tmp);
        let db = CardDb::new(&tmp);
        let mut tracker = GameTracker::new(Vec::new());
        let mut parser = PowerParser::new();

        let sample_lines = [
            "D 10:00:01.000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 10:00:01.000 GameState.DebugPrintPower() -     GameEntity EntityID=1",
            "D 10:00:01.000 GameState.DebugPrintPower() -         tag=TURN value=7",
            "D 10:00:01.000 GameState.DebugPrintPower() -         tag=STEP value=MAIN_ACTION",
            "D 10:00:01.000 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1 GameAccountId=[hi=1 lo=2]",
            "D 10:00:01.000 GameState.DebugPrintPower() -         tag=HERO_ENTITY value=64",
            "D 10:00:01.000 GameState.DebugPrintPower() -         tag=RESOURCES value=7",
            "D 10:00:01.000 GameState.DebugPrintPower() -         tag=CURRENT_PLAYER value=1",
            "D 10:00:01.000 GameState.DebugPrintPower() -     Player EntityID=3 PlayerID=2 GameAccountId=[hi=1 lo=3]",
            "D 10:00:01.000 GameState.DebugPrintPower() -         tag=HERO_ENTITY value=66",
            "D 10:00:01.000 GameState.DebugPrintGame() - GameType=GT_ARENA",
            "D 10:00:01.000 GameState.DebugPrintGame() - PlayerID=1, PlayerName=测试玩家",
            "D 10:00:01.000 GameState.DebugPrintGame() - PlayerID=2, PlayerName=竞技场对手",
            "D 10:00:01.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [entityName=吉安娜 id=64 zone=PLAY zonePos=0 cardId=HERO_08 player=1] CardID=HERO_08",
            "D 10:00:01.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 10:00:01.000 GameState.DebugPrintPower() -     tag=HEALTH value=30",
            "D 10:00:01.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [entityName=雷克萨 id=66 zone=PLAY zonePos=0 cardId=HERO_05 player=2] CardID=HERO_05",
            "D 10:00:01.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 10:00:01.000 GameState.DebugPrintPower() -     tag=HEALTH value=30",
            "D 10:00:01.000 GameState.DebugPrintPower() -     tag=DAMAGE value=16",
            "D 10:00:01.000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=10 CardID=",
            "D 10:00:01.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 10:00:01.000 GameState.DebugPrintPower() -     tag=ZONE value=DECK",
            "D 10:00:01.000 GameState.DebugPrintPower() - SHOW_ENTITY - Updating Entity=[entityName=UNKNOWN id=10 zone=DECK zonePos=0 cardId= player=1] CardID=CS2_029",
            "D 10:00:01.000 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 10:00:01.000 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=1",
            // PowerTaskList 重复行应被忽略
            "D 10:00:01.100 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=99",
        ];

        for line in sample_lines {
            parser.parse_line(line, &mut tracker, &db);
        }

        let snap = tracker.snapshot(&db);
        assert_eq!(snap.mode, GameMode::ArenaMatch);
        assert_eq!(snap.turn, 7);
        assert_eq!(snap.my_name, "测试玩家");
        assert_eq!(snap.opp_hero_hp, 14);
        assert_eq!(snap.my_hand.len(), 1);
        assert_eq!(snap.my_hand[0].name, "火球术");
    }

    #[test]
    fn hand_and_plays_follow_local_player_and_reset() {
        let db = CardDb::new(std::path::Path::new("target/test-fixtures"));
        let mut tr = GameTracker::new(vec![]);
        let mut parser = PowerParser::new();
        for line in [
            "CREATE_GAME",
            "FULL_ENTITY - Creating ID=10 CardID=","tag=CONTROLLER value=2","tag=ZONE value=DECK",
            "SHOW_ENTITY - Updating Entity=10 CardID=CS2_033","tag=ZONE value=HAND",
            "FULL_ENTITY - Creating ID=11 CardID=CS2_024","tag=CONTROLLER value=2","tag=ZONE value=HAND",
            "TAG_CHANGE Entity=11 tag=ZONE value=GRAVEYARD",
            "FULL_ENTITY - Creating ID=12 CardID=","tag=CONTROLLER value=1","tag=ZONE value=DECK",
            "SHOW_ENTITY - Updating Entity=12 CardID=CS2_029","tag=ZONE value=HAND",
            "BLOCK_START BlockType=PLAY Entity=12",
            "FULL_ENTITY - Creating ID=13 CardID=HERO_08bp","tag=CONTROLLER value=2","tag=ZONE value=PLAY",
            "BLOCK_START BlockType=PLAY Entity=[id=13 zone=PLAY player=2] EffectCardId= Target=[id=10 zone=HAND player=2]",
            "BLOCK_START BlockType=PLAY Entity=10",
            "TAG_CHANGE Entity=10 tag=ZONE value=PLAY",
            "TAG_CHANGE Entity=10 tag=ZONE value=HAND",
            "FULL_ENTITY - Creating ID=14 CardID=GAME_005","tag=CONTROLLER value=2","tag=ZONE value=HAND",
            "BLOCK_START BlockType=PLAY Entity=14","TAG_CHANGE Entity=14 tag=ZONE value=GRAVEYARD",
            "BLOCK_START BlockType=PLAY Entity=10",
            "TAG_CHANGE Entity=10 tag=ZONE value=PLAY",
        ] {parser.parse_line(&format!("GameState.DebugPrintPower() - {line}"),&mut tr,&db);}
        let snap = tr.snapshot(&db);
        assert_eq!(tr.local_player_id, 2);
        assert!(snap.my_hand.is_empty());
        assert_eq!(snap.my_played_cards.len(), 2);
        assert_eq!(snap.my_played_cards[0].card_id, "CS2_033");
        assert_eq!(snap.my_played_cards[0].total, 2);
        assert_eq!(snap.my_played_cards[1].card_id, "GAME_005");
        parser.parse_line("GameState.DebugPrintPower() - CREATE_GAME", &mut tr, &db);
        assert!(tr.snapshot(&db).my_played_cards.is_empty());
    }

    #[test]
    fn test_secret_elimination_and_quest_progress() {
        let tmp = std::env::temp_dir().join("hearthledger_secret_quest_test");
        let _ = fs::remove_dir_all(&tmp);
        let db = CardDb::new(&tmp);
        let quests = vec![crate::config::QuestItem {
            id: "q1".to_string(),
            name: "施放 5 个法术".to_string(),
            quest_type: "play_spells".to_string(),
            class_filter: String::new(),
            current: 0,
            target: 5,
            reward_xp: 1000,
            completed: false,
        }];
        let mut tracker = GameTracker::new(quests);
        let mut parser = PowerParser::new();

        let lines = [
            "D 10:00:01.000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 10:00:01.000 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1",
            "D 10:00:01.000 GameState.DebugPrintPower() -         tag=HERO_ENTITY value=64",
            "D 10:00:01.000 GameState.DebugPrintPower() -     Player EntityID=3 PlayerID=2",
            "D 10:00:01.000 GameState.DebugPrintPower() -         tag=HERO_ENTITY value=66",
            "D 10:00:01.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [id=66 cardId=HERO_08 player=2] CardID=HERO_08",
            "D 10:00:01.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 10:00:01.000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=45 CardID=",
            "D 10:00:01.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 10:00:01.000 GameState.DebugPrintPower() -     tag=CLASS value=MAGE",
            "D 10:00:01.000 GameState.DebugPrintPower() -     tag=ZONE value=SECRET",
            "D 10:00:01.000 GameState.DebugPrintPower() - FULL_ENTITY - Updating [id=30 cardId=CS2_024 player=1] CardID=CS2_024",
            "D 10:00:01.000 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 10:00:01.000 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 10:00:01.000 GameState.DebugPrintPower() - BLOCK_START BlockType=PLAY Entity=[entityName=寒冰箭 id=30 zone=HAND zonePos=1 cardId=CS2_024 player=1]",
            "D 10:00:01.000 GameState.DebugPrintPower() - BLOCK_END",
        ];
        for l in lines {
            parser.parse_line(l, &mut tracker, &db);
        }

        let snap = tracker.snapshot(&db);
        assert_eq!(snap.quests[0].current, 1, "打出一张法术应自动推进任务计数 +1");
        assert_eq!(snap.opp_secrets.len(), 1);
        assert!(
            !snap.opp_secrets[0].possible_names.iter().any(|n| n == "法术反制"),
            "施放法术未触发奥秘时应自动排除法术反制"
        );
    }
}
