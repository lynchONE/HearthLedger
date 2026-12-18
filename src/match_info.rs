//! 只从公开的对局时钟、场上实体和进度标签构造双方栏。
use crate::gamestate::{DeckCardView, Entity, GameMode, GameSnapshot, GameTracker, PlayerMeta};
use chrono::{Local, NaiveTime, Timelike};
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub timer: bool,
    pub show_fuse: bool,
    pub mana: bool,
    pub board: bool,
    pub show_hero_power: bool,
    pub graveyard: bool,
    pub hide_grave_generated: bool,
    pub mechanics: bool,
    pub order: bool,
    pub privacy: bool,
    pub left_cost: bool,
    pub right_cost: bool,
    pub hide_generated: bool,
    pub spent: bool,
    pub keep_trade_order: bool,
    pub color_mana_cost: bool,
    pub group_by_zone: bool,
    pub darken_used_cards: bool,
    pub show_control_bar: bool,
    pub show_title_bar: bool,
    pub show_top_separately: bool,
    pub show_bottom_separately: bool,
    pub show_plagues_on_top: bool,
    pub show_global_effects: bool,
    pub show_dk_runes: bool,
    pub show_draw_prob: bool,
    pub show_secrets_helper: bool,
    pub show_counters: bool,
    pub show_attack_counter: bool,
    pub show_board_order: bool,
    pub show_stats_change: bool,
    pub show_updated_cost: bool,
    pub show_transformed_into: bool,
    pub show_missing_cards: bool,
    pub show_max_resources: bool,
    pub show_discover_overlay: bool,
    pub show_discovery_zone: bool,
    pub show_generated_separate_zone: bool,
    pub hide_opp_in_mulligan: bool,
    pub close_on_game_end: bool,
    pub show_deck_winrate: bool,
    pub show_matchup_winrate: bool,
    // 第三批 Firestone 精细化对齐开关
    pub show_weapon_board_order: bool,
    pub sort_hand_by_zone_order: bool,
    pub opp_sort_hand_by_zone_order: bool,
    pub show_unknown_cards: bool,
    pub show_opp_turn_draw: bool,
    pub show_opp_buff_in_hand: bool,
    pub show_opp_seq_info: bool,
    pub highlight_related_cards: bool,
    pub secrets_go_to_bottom: bool,
    pub use_enchantment_name: bool,
    pub show_opp_attack_counter: bool,
    pub opp_group_by_zone: bool,
    pub opp_darken_used_cards: bool,
    pub group_same_cards_together: bool,
    /// 被用户隐藏的计数器槽位 ID（空表示全部按需显示）
    pub disabled_counters: Vec<usize>,
    pub disabled_modes: Vec<String>,
}

impl Default for Options {
    fn default() -> Self {
        // 默认严格对齐 Firestone 记牌器（0a30f06）的默认设置
        Self {
            timer: true,
            show_fuse: true,
            mana: false,
            board: false,
            show_hero_power: false,
            graveyard: false,
            hide_grave_generated: false,
            mechanics: true,
            order: true,
            privacy: false,
            left_cost: false,
            right_cost: false,
            hide_generated: false,
            spent: false,
            keep_trade_order: false,
            color_mana_cost: true,
            group_by_zone: true,
            darken_used_cards: true,
            show_control_bar: true,
            show_title_bar: true,
            show_top_separately: true,
            show_bottom_separately: true,
            show_plagues_on_top: true,
            show_global_effects: true,
            show_dk_runes: true,
            show_draw_prob: false,
            show_secrets_helper: true,
            show_counters: true,
            show_attack_counter: true,
            show_board_order: true,
            show_stats_change: true,
            show_updated_cost: true,
            show_transformed_into: true,
            show_missing_cards: true,
            show_max_resources: true,
            show_discover_overlay: true,
            show_discovery_zone: true,
            show_generated_separate_zone: false,
            hide_opp_in_mulligan: true,
            close_on_game_end: true,
            show_deck_winrate: true,
            show_matchup_winrate: true,
            show_weapon_board_order: false,
            sort_hand_by_zone_order: true,
            opp_sort_hand_by_zone_order: false,
            show_unknown_cards: true,
            show_opp_turn_draw: true,
            show_opp_buff_in_hand: true,
            show_opp_seq_info: true,
            highlight_related_cards: true,
            secrets_go_to_bottom: true,
            use_enchantment_name: false,
            show_opp_attack_counter: true,
            opp_group_by_zone: true,
            opp_darken_used_cards: true,
            group_same_cards_together: false,
            disabled_counters: vec![],
            disabled_modes: vec![],
        }
    }
}

#[derive(Default, Clone, Debug)]
pub struct Entry {
    pub runes: [u8; 3],
    pub attached: i32,
    pub summon_counted: bool,
    pub played_turn: Option<i32>,
    pub sequence: u32,
    pub turn: i32,
    pub progress: i32,
    pub goal: i32,
    pub objective: bool,
}
#[derive(Default, Clone, Debug)]
pub struct Timing {
    pub game_type: String,
    pub sequence: u32,
    pub game: Option<Instant>,
    pub turn: Option<Instant>,
    pub ready_turn: Option<i32>,
    pub my_total_secs: u64,
    pub opp_total_secs: u64,
    pub active_is_mine: Option<bool>,
}

impl Timing {
    /// 切换回合时将上一回合累计时长结算给对应玩家（单回合上限 300 秒以防休眠/回放跳变）
    pub fn on_turn_ready(&mut self, turn: i32, now: Instant, is_mine: bool) {
        if self.ready_turn == Some(turn) {
            return;
        }
        if let (Some(prev), Some(was_mine)) = (self.turn, self.active_is_mine) {
            let delta = now.saturating_duration_since(prev).as_secs().min(300);
            if was_mine {
                self.my_total_secs = self.my_total_secs.saturating_add(delta);
            } else {
                self.opp_total_secs = self.opp_total_secs.saturating_add(delta);
            }
        }
        self.ready_turn = Some(turn);
        self.turn = Some(now);
        self.active_is_mine = Some(is_mine);
    }
}

fn age(start: u32, now: u32) -> u32 {
    if start > now && start - now > 12 * 3600 {
        now + 86400 - start
    } else {
        now.saturating_sub(start)
    }
}

// Power.log 只有时刻。恢复到本局时按本机时间倒推，之后用单调时钟刷新。
pub fn log_instant(line: &str) -> Instant {
    let now = Instant::now();
    let Some(start) = line
        .split_ascii_whitespace()
        .nth(1)
        .and_then(|v| v.get(..8))
        .and_then(|s| NaiveTime::parse_from_str(s, "%H:%M:%S").ok())
    else {
        return now;
    };
    let elapsed = age(
        start.num_seconds_from_midnight(),
        Local::now().num_seconds_from_midnight(),
    );
    now.checked_sub(std::time::Duration::from_secs(elapsed as u64))
        .unwrap_or(now)
}

impl PlayerMeta {
    pub fn available(&self) -> i32 {
        // 回合开始时 RESOURCES_USED 已包含被过载锁定的水晶。
        (self.resources + self.temp_resources - self.resources_used.max(self.locked)).max(0)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct BoardRow {
    pub entity: i32,
    pub card: DeckCardView,
    pub kind: &'static str,
    pub stat: String,
    pub turn: i32,
    pub sequence: u32,
    pub position: i32,
    pub status: String,
}

impl BoardRow {
    fn new(e: &Entity) -> Self {
        let (kind, stat) = match (e.zone.as_str(), e.card_type.as_str()) {
            ("SECRET", _) => (
                if e.secret { "奥秘" } else { "效果" },
                if e.entry.goal > 0 {
                    format!("{}/{}", e.entry.progress, e.entry.goal)
                } else {
                    String::new()
                },
            ),
            (_, "ENCHANTMENT") => {
                let duration = if e.text.contains("本回合") || e.text.contains("直到回合结束") {
                    "本回合"
                } else if e.text.contains("本局对战") || e.card_id == "TTN_850e1" {
                    "本局"
                } else if e.text.contains("下一张") || e.text.contains("下一个") {
                    "下次"
                } else {
                    ""
                };
                ("附加", duration.into())
            }
            (_, "HERO_POWER") => ("技能", if e.exhausted { "已用" } else { "" }.to_owned()),
            (_, "WEAPON") => (
                "武器",
                format!("{}/{}", e.attack, (e.durability - e.damage).max(0)),
            ),
            (_, "LOCATION") => (
                "地标",
                format!("余 {}", (e.health.max(e.durability) - e.damage).max(0)),
            ),
            _ => ("随从", format!("{}/{}", e.attack, e.remaining_health())),
        };
        let mut status = [
            (e.dormant, "休眠"),
            (e.frozen, "冻结"),
            (e.taunt, "嘲讽"),
            (e.divine_shield, "圣盾"),
            (e.stealth, "潜行"),
            (e.immune, "免疫"),
            (e.reborn, "复生"),
            (e.windfury, "风怒"),
            (e.lifesteal, "吸血"),
            (e.poisonous, "剧毒"),
            (e.cant_attack, "无法攻击"),
        ]
        .into_iter()
        .filter_map(|(flag, name)| flag.then_some(name))
        .collect::<Vec<_>>()
        .join("、");
        if e.card_type == "ENCHANTMENT" {
            status = e.text.clone();
        }
        let mut card = DeckCardView::from(e);
        card.created = e.extra_copy();
        if e.card_type == "ENCHANTMENT" {
            // 对齐 Firestone：附加效果若以 e\d* 结尾（如 TTN_850e1），使用源牌原画（TTN_850 海拉）
            let trimmed = e.card_id.trim_end_matches(|c: char| c.is_ascii_digit());
            if let Some(src) = trimmed.strip_suffix('e') {
                if src.len() >= 4 {
                    card.art_override = src.to_string();
                }
            }
        }
        Self {
            entity: e.id,
            card,
            kind,
            stat,
            turn: e.entry.turn,
            sequence: e.entry.sequence,
            position: e.zone_pos,
            status,
        }
    }

    pub fn hover_id(&self, left: bool) -> String {
        format!(
            "board:{left}:{}:{}:{}:{}:{}:{}",
            self.entity, self.card.card_id, self.sequence, self.stat, self.status, self.card.cost
        )
    }
}

#[derive(Default, Clone, Debug, Serialize)]
pub struct Table {
    pub game_type: String,
    pub left: Vec<BoardRow>,
    pub right: Vec<BoardRow>,
    pub my_locked: i32,
    pub opp_locked: i32,
    #[serde(skip)]
    pub clock: Timing,
    #[serde(skip)]
    pub options: Options,
    #[serde(skip)]
    pub spent: Vec<DeckCardView>,
    #[serde(skip)]
    pub all_plays: Option<Vec<DeckCardView>>,
}

impl GameSnapshot {
    pub fn in_match(&self) -> bool {
        matches!(self.mode, GameMode::Constructed | GameMode::ArenaMatch)
    }
    pub fn field(&self, left: bool) -> &[BoardRow] {
        if !self.in_match() || !self.table.options.board {
            return &[];
        }
        if left {
            &self.table.left
        } else {
            &self.table.right
        }
    }
    /// 当前公开的持续效果/任务/附加效果（独立于战场区开关，供 Firestone 当前效果区使用）
    pub fn raw_field(&self, left: bool) -> &[BoardRow] {
        if !self.in_match() {
            return &[];
        }
        if left {
            &self.table.left
        } else {
            &self.table.right
        }
    }
    pub fn apply_options(&mut self, options: &Options) {
        self.table.options = options.clone();
        if options.privacy {
            self.my_name.clear();
            self.opp_name.clear();
        }
        if !self.in_match() {
            return;
        }
        if options.hide_grave_generated {
            self.my_graveyard.retain(|c| !c.created);
            self.opp_graveyard.retain(|c| !c.created);
        }
        if options.hide_generated || options.right_cost || options.group_same_cards_together {
            // 悬停联动需要原始的出牌顺序和所有衍生牌。
            self.table.all_plays = Some(self.my_played_cards.clone());
        }
        for (rows, by_cost) in [
            (&mut self.my_played_cards, options.right_cost),
            (&mut self.opp_played_cards, options.left_cost),
        ] {
            if options.hide_generated {
                rows.retain(|r| !r.created);
            }
            if options.group_same_cards_together {
                let mut merged: Vec<DeckCardView> = Vec::with_capacity(rows.len());
                for r in rows.drain(..) {
                    if let Some(ex) = merged.iter_mut().find(|m| !r.card_id.is_empty() && m.card_id == r.card_id) {
                        ex.total += r.total;
                        ex.remaining += r.remaining;
                        ex.created &= r.created;
                        ex.stolen |= r.stolen;
                        ex.countered |= r.countered;
                    } else {
                        merged.push(r);
                    }
                }
                *rows = merged;
            }
            if by_cost {
                rows.sort_by(|a, b| (a.cost, &a.name).cmp(&(b.cost, &b.name)));
            }
        }
    }
    pub fn graveyard(&self, left: bool) -> &[DeckCardView] {
        if !self.in_match() || !self.table.options.graveyard {
            return &[];
        }
        if left {
            &self.opp_graveyard
        } else {
            &self.my_graveyard
        }
    }
    pub fn spent_rows(&self) -> &[DeckCardView] {
        if self.table.options.spent {
            &self.table.spent
        } else {
            &[]
        }
    }
    #[cfg(test)]
    pub fn clock_text(&self, left: bool) -> String {
        let since = if left {
            self.table.clock.game
        } else {
            self.table.clock.turn
        };
        let label = if left {
            "对局"
        } else if self.is_my_turn {
            "我方"
        } else {
            "对手"
        };
        if self.is_demo {
            return if left {
                "对局 06:32".into()
            } else {
                "我方 00:28".into()
            };
        }
        if let Some(since) = since {
            let secs = since.elapsed().as_secs();
            format!("{label} {:02}:{:02}", secs / 60, secs % 60)
        } else if !left && self.step.starts_with("BEGIN_") {
            "换牌中".into()
        } else {
            format!("{label} --:--")
        }
    }

    /// 返回 (整局秒数, 我方累计秒数, 对手累计秒数, 我方当前回合秒数, 对手当前回合秒数)
    pub fn timer_stats(&self) -> (u64, u64, u64, Option<u64>, Option<u64>) {
        if self.is_demo {
            return (392, 168, 224, Some(28), None);
        }
        let match_secs = self.table.clock.game.map_or(0, |t| t.elapsed().as_secs());
        let curr = self
            .table
            .clock
            .turn
            .filter(|_| !self.step.starts_with("BEGIN_"))
            .map(|t| t.elapsed().as_secs());
        let active_mine = self.table.clock.active_is_mine.unwrap_or(self.is_my_turn);
        let (my_curr, opp_curr) = if active_mine {
            (curr, None)
        } else {
            (None, curr)
        };
        let my_total = self.table.clock.my_total_secs + my_curr.unwrap_or(0);
        let opp_total = self.table.clock.opp_total_secs + opp_curr.unwrap_or(0);
        (match_secs, my_total, opp_total, my_curr, opp_curr)
    }
}

impl GameTracker {
    pub fn populate_table(&self, s: &mut GameSnapshot, db: &crate::carddb::CardDb) {
        if !s.in_match() {
            return;
        }
        s.table.game_type.clone_from(&self.timing.game_type);
        s.table.clock = self.timing.clone();
        let me = self.local_player_id;
        s.table.my_locked = self.players.get(&me).map_or(0, |p| p.locked);
        s.table.opp_locked = self.players.get(&(3 - me)).map_or(0, |p| p.locked);
        for e in self.entities.values().filter(|e| matches!(e.controller, 1 | 2)) {
            if e.zone == "PLAY"
                && e.card_type == "ENCHANTMENT"
                && !e.card_id.is_empty()
                && !e.name.is_empty()
                && e.entry.attached > 0
            {
                // 附加效果归属取目标。对方施加的效果也要列在受影响的一侧。
                let owner = self.player_by_entity.get(&e.entry.attached).copied().or_else(|| {
                    self.players
                        .values()
                        .find(|p| p.hero_entity_id == e.entry.attached)
                        .map(|p| p.player_id)
                });
                if let Some(id @ (1 | 2)) = owner {
                    let rows = if id == me {
                        &mut s.table.right
                    } else {
                        &mut s.table.left
                    };
                    let mut row = BoardRow::new(e);
                    if !row.card.art_override.is_empty() {
                        if let Some(src) = db.get_by_id(&row.card.art_override) {
                            row.card.source_name = src.name;
                        }
                    }
                    rows.push(row);
                }
                continue;
            }
            let ours = e.controller == me;
            let visible = match e.zone.as_str() {
                "PLAY" => matches!(
                    e.card_type.as_str(),
                    "MINION" | "LOCATION" | "WEAPON" | "HERO_POWER"
                ),
                "SECRET" => !e.card_id.is_empty() && (ours || e.entry.objective),
                _ => false,
            };
            if visible {
                let rows = if ours {
                    &mut s.table.right
                } else {
                    &mut s.table.left
                };
                rows.push(BoardRow::new(e));
            }
        }
        for rows in [&mut s.table.left, &mut s.table.right] {
            rows.sort_by_key(|r| {
                (
                    match r.kind {
                        "效果" | "奥秘" | "附加" => 0,
                        "随从" | "地标" => 1,
                        "武器" => 2,
                        _ => 3,
                    },
                    r.position,
                    r.sequence,
                    r.entity,
                )
            });
            // 显示双方当前在场的随从、地标和武器间的相对先后，避免将实体编号误当顺序。
        }
        let mut seq: Vec<_> = s
            .table
            .left
            .iter()
            .chain(&s.table.right)
            .filter(|r| matches!(r.kind, "随从" | "地标" | "武器") && r.sequence > 0)
            .map(|r| r.sequence)
            .collect();
        seq.sort_unstable();
        for r in s.table.left.iter_mut().chain(&mut s.table.right) {
            r.sequence = seq.binary_search(&r.sequence).map_or(0, |i| i as u32 + 1);
        }
    }
}

#[cfg(test)]
mod tests;
