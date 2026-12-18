//! 只记录公开效果确定的位置。牌库里的 zonePos 通常为 0，不能作为抽牌顺序。
use crate::carddb::CardDb;
use crate::gamestate::{DeckCardView, Entity, GameMode, GameSnapshot, GameTracker};
use crate::parser::power::extract_entity_id;
use serde::Serialize;

#[derive(Default, Debug)]
pub struct Order {
    top: Vec<Mark>,
    bottom: Vec<Mark>,
    choice: Option<Choice>,
    /// 当前进行中的己方 GENERAL（发现/抉择）三选一实体 ID 列表
    active_discover_id: Option<i32>,
    active_discover: Vec<i32>,
    sorted: Option<i32>,
    discoveries: std::collections::VecDeque<(i32, String)>,
}

impl Order {
    pub fn clear_discover(&mut self) -> bool {
        let had = !self.active_discover.is_empty() || self.active_discover_id.is_some();
        self.active_discover_id = None;
        self.active_discover.clear();
        had
    }
}

#[derive(Debug)]
struct Mark {
    id: i32,
    source: i32,
}

#[derive(Debug, Default)]
struct Choice {
    id: i32,
    source: i32,
    offers: Vec<i32>,
    confirmed: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Positioned {
    pub entity: i32,
    pub label: String,
    pub source: String,
    pub card: DeckCardView,
}

fn base(id: &str) -> &str {
    id.strip_prefix("CORE_").unwrap_or(id)
}

pub fn fixed_creation(source: &Entity, local: i32) -> Option<String> {
    if source.controller != local {
        return None;
    }
    match base(&source.card_id) {
        "WW_041" | "WW_043" => Some("WW_044t".into()),
        "TSC_653" | "EDR_978" => Some(base(&source.card_id).into()),
        cid @ ("TSC_912" | "TSC_913" | "TSC_919" | "TSC_039" | "TSC_927" | "TSC_057" | "TSC_945"
        | "TSC_644" | "TSC_776" | "TSC_772" | "TSC_775") => Some(format!("{cid}t")),
        _ => None,
    }
}

fn dredges(card: &Entity) -> bool {
    !card.text.contains("对手探底")
        && base(&card.card_id) != "TID_700"
        && (card.dredge
            || card.text.contains("探底")
            || matches!(
                base(&card.card_id),
                "TID_099" | "TSC_909" | "TSC_654" | "TSC_916" | "VAC_320"
            ))
}

impl Order {
    pub fn end_effect(&mut self, source: i32) {
        self.discoveries.retain(|(s, _)| *s != source);
    }

    pub fn discovered(&mut self, source: i32) -> Option<String> {
        let i = self.discoveries.iter().position(|(s, _)| *s == source)?;
        self.discoveries.remove(i).map(|(_, cid)| cid)
    }

    pub fn remove(&mut self, id: i32) {
        self.top.retain(|m| m.id != id);
        self.bottom.retain(|m| m.id != id);
    }

    fn put(&mut self, id: i32, source: i32, top: bool) {
        self.remove(id);
        let mark = Mark { id, source };
        if top {
            self.top.insert(0, mark);
        } else {
            self.bottom.push(mark);
        }
    }

    // 新生成的牌可能先收到 ZONE，稍后才有 CONTROLLER、CardID 和 CREATOR。
    pub fn placed(&mut self, id: i32, source: &Entity, entering: bool, local: i32) {
        if let Some(top) = Self::placement(source, entering, local) {
            self.put(id, source.id, top);
        }
    }

    // 用目标牌库所属玩家判断效果方向，同一条规则可用于双方。
    pub fn placement(source: &Entity, entering: bool, owner: i32) -> Option<bool> {
        let cid = base(&source.card_id);
        let ours = source.controller == owner;
        let top = match cid {
            "WORK_031" | "WORK_014" | "BE_150" | "EDR_100t8" if ours && entering => true,
            "ETC_111" | "EDR_517B" | "EDR_517" if !ours && entering => true,
            "VAC_423" if ours => true,
            "TSC_912" | "TSC_913" | "TSC_919" | "TSC_039" | "TSC_927" | "TSC_057" | "TSC_945" | "TSC_644"
            | "TSC_653" | "TSC_067" | "TSC_776" | "TSC_772" | "TSC_775" | "TID_920" | "WW_041" | "WW_043"
            | "EDR_978" | "TIME_730" | "JAIL_399" | "TSC_908"
                if ours && entering =>
            {
                false
            }
            "TSC_933" if !ours && entering => false,
            _ => return None,
        };
        Some(top)
    }

    pub fn reorder(&mut self, source: &Entity, local: i32) {
        match (base(&source.card_id), source.controller == local) {
            ("SCH_428" | "MAW_016" | "BE_250", true) => {
                *self = Self {
                    sorted: Some(source.id),
                    ..Default::default()
                };
            }
            // 对手改变我方下一抽，但本地看不到他选择了什么。
            ("TID_700" | "TLC_521" | "CAP_403" | "CAP_401", false) => *self = Self::default(),
            ("TSC_908", true) => self.bottom.clear(),
            _ => {}
        }
    }

    pub fn populate(&self, tr: &GameTracker, snap: &mut GameSnapshot) {
        if !matches!(snap.mode, GameMode::Constructed | GameMode::ArenaMatch) {
            return;
        }
        // 填充当前进行中的发现/抉择候选（仅展示已公开 CardID 的实体，牌库为空时也生效）
        snap.current_choices = self
            .active_discover
            .iter()
            .filter_map(|eid| tr.entities.get(eid))
            .filter(|e| !e.card_id.is_empty())
            .map(DeckCardView::from)
            .collect();
        if snap.my_deck_count <= 0 {
            return;
        }
        let in_deck = |m: &Mark| {
            tr.entities
                .get(&m.id)
                .filter(|e| e.zone == "DECK" && e.controller == tr.local_player_id)
        };
        let top: Vec<_> = self.top.iter().filter_map(|m| Some((m, in_deck(m)?))).collect();
        let bottom: Vec<_> = self
            .bottom
            .iter()
            .filter_map(|m| Some((m, in_deck(m)?)))
            .collect();
        let mut push = |m: &Mark, e: &Entity, label: String| {
            let source = tr
                .entities
                .get(&m.source)
                .map(|s| {
                    if s.name.is_empty() {
                        s.card_id.clone()
                    } else {
                        s.name.clone()
                    }
                })
                .unwrap_or_default();
            snap.deck_order.push(Positioned {
                entity: e.id,
                card: DeckCardView::from(e),
                source,
                label,
            });
        };
        for (i, (m, e)) in top.iter().enumerate() {
            push(
                m,
                e,
                if i == 0 {
                    "下一张".into()
                } else {
                    format!("顶 {}", i + 1)
                },
            );
        }
        for (m, e) in &bottom {
            push(m, e, "库底".into());
        }
        let n = snap.my_deck_count;
        let known: i32 = snap.my_deck_remaining.iter().map(|c| c.remaining).sum();
        let fixed = top.first().map(|(_, e)| e.card_id.as_str());
        if let Some(next) = fixed {
            for card in &mut snap.my_deck_remaining {
                card.draw_prob_pct = if card.card_id == next { 100. } else { 0. };
            }
            return;
        }
        let free = n - bottom.len() as i32;
        let exact_bottom = bottom.iter().all(|(_, e)| !e.card_id.is_empty());
        // 没有完整牌表时不能假设未知牌的费用或类型。相同费用保留所有平手候选。
        let sorted = self.sorted.and_then(|id| tr.entities.get(&id)).filter(|_| {
            known == n
                && free > 0
                && exact_bottom
                && snap.my_deck_remaining.iter().all(|c| !c.card_type.is_empty())
        });
        let priority = |card: &DeckCardView| match sorted.map(|s| base(&s.card_id)) {
            Some("BE_250") => i32::from(card.card_type == "SPELL"),
            Some(_) => card.cost,
            None => 0,
        };
        let eligible = |card: &DeckCardView| {
            let blocked = if free > 0 {
                bottom.iter().filter(|(_, e)| e.card_id == card.card_id).count() as i32
            } else {
                0
            };
            (card.remaining - blocked).max(0)
        };
        if sorted.is_some() || (free > 0 && !bottom.is_empty()) {
            let best = snap
                .my_deck_remaining
                .iter()
                .filter(|c| eligible(c) > 0)
                .map(priority)
                .max()
                .unwrap_or(0);
            let pool: i32 = snap
                .my_deck_remaining
                .iter()
                .filter(|c| priority(c) == best)
                .map(eligible)
                .sum();
            let denom = if sorted.is_some() { pool } else { free.max(pool) };
            for card in &mut snap.my_deck_remaining {
                card.draw_prob_pct = if priority(card) == best && denom > 0 {
                    100. * eligible(card) as f32 / denom as f32
                } else {
                    0.
                };
            }
        }
        // 最后只剩一种可能的正常抽牌，包含同名多张和排除已知库底的情况。
        if known == n && exact_bottom {
            if let Some(c) = snap.my_deck_remaining.iter().find(|c| c.draw_prob_pct == 100.) {
                if free == 0 && !snap.deck_order.is_empty() {
                    snap.deck_order[0].label = "下一张".into();
                } else {
                    let mut card = c.clone();
                    card.remaining = 1;
                    card.total = 1;
                    snap.deck_order.insert(
                        0,
                        Positioned {
                            entity: 0,
                            label: "下一张".into(),
                            source: sorted
                                .map(|e| format!("{} · 按牌表推算", e.name))
                                .unwrap_or_else(|| "按剩余牌和已知库底推算".into()),
                            card,
                        },
                    );
                }
            }
        }
    }
}

impl GameTracker {
    // 发现面板的实体通常是 SETASIDE 中的临时复制。只有关联到本人的牌库实体才能标位置。
    fn original(&self, option: i32) -> Option<i32> {
        let e = self.entities.get(&option)?;
        let id = if e.zone == "DECK" { option } else { e.trace.copy };
        let target = self.entities.get(&id)?;
        (target.controller == self.local_player_id
            && target.zone == "DECK"
            && !e.card_id.is_empty()
            && (target.card_id.is_empty() || target.card_id == e.card_id))
            .then_some(id)
    }

    pub fn deck_choice(&mut self, line: &str, db: &CardDb) -> bool {
        let offers = line.contains("GameState.DebugPrintEntityChoices() - ");
        let chosen = line.contains("GameState.DebugPrintEntitiesChosen() - ");
        if !offers && !chosen {
            return false;
        }
        let Some((_, payload)) = line.split_once("() - ") else {
            return false;
        };
        let payload = payload.trim();
        if let Some(rest) = payload.strip_prefix("id=") {
            let id = rest.split_whitespace().next().and_then(|s| s.parse::<i32>().ok());
            if offers {
                self.deck_order.choice =
                    id.filter(|_| payload.contains("ChoiceType=GENERAL"))
                        .map(|id| Choice {
                            id,
                            ..Default::default()
                        });
                if payload.contains("ChoiceType=GENERAL") {
                    self.deck_order.active_discover_id = id;
                    self.deck_order.active_discover.clear();
                }
            } else {
                if self.deck_order.active_discover_id.is_some()
                    && self.deck_order.active_discover_id == id
                {
                    self.deck_order.clear_discover();
                    if let Some(c) = &mut self.deck_order.choice {
                        c.confirmed = Some(c.id) == id;
                    }
                    return true;
                }
                if let Some(c) = &mut self.deck_order.choice {
                    c.confirmed = Some(c.id) == id;
                }
            }
            return false;
        }
        let Some(c) = &mut self.deck_order.choice else {
            return false;
        };
        let Some(id) = extract_entity_id(payload) else {
            return false;
        };
        if offers && payload.starts_with("Source=") {
            c.source = id;
            return false;
        }
        if !payload.starts_with("Entities[") {
            return false;
        }
        let Some(src) = self
            .entities
            .get(&c.source)
            .filter(|e| e.controller == self.local_player_id)
        else {
            if offers && self.deck_order.active_discover_id == Some(c.id) {
                self.deck_order.clear_discover();
            }
            return false;
        };
        let mut discover_changed = false;
        if offers && self.deck_order.active_discover_id == Some(c.id) {
            if !self.deck_order.active_discover.contains(&id) {
                self.deck_order.active_discover.push(id);
                discover_changed = true;
            }
        }
        let dredge = dredges(src);
        let source_id = src.card_id.clone();
        let cid = base(&source_id);
        if !dredge
            && !matches!(
                cid,
                "BT_323" | "VAC_444" | "TIME_701" | "WW_092" | "BE_150" | "TIME_730"
            )
        {
            return discover_changed;
        }
        let source = c.source;
        if offers {
            if c.offers.contains(&id) {
                return false;
            }
            c.offers.push(id);
        } else if !c.confirmed || !c.offers.contains(&id) {
            return false;
        }
        if matches!(cid, "BE_150" | "TIME_730") {
            if chosen {
                if let Some(visible) = self.entities.get(&id).filter(|e| !e.card_id.is_empty()) {
                    self.deck_order
                        .discoveries
                        .push_back((source, visible.card_id.clone()));
                }
                self.deck_order.choice = None;
            }
            return false;
        }
        let Some(original) = self.original(id) else {
            return false;
        };
        if offers {
            let card_id = self.entities[&id].card_id.clone();
            let original_card = self.entities.get_mut(&original).unwrap();
            if original_card.card_id.is_empty() {
                original_card.card_id = card_id;
                original_card.enrich_from_db(db);
            }
            if dredge || cid == "WW_092" {
                self.deck_order.put(original, source, false);
            }
        } else {
            let c = self.deck_order.choice.take().unwrap();
            if cid == "TIME_701" {
                for other in c.offers.into_iter().filter(|&i| i != id) {
                    if let Some(target) = self.original(other) {
                        self.deck_order.put(target, source, false);
                    }
                }
            } else if cid == "VAC_444" {
                self.deck_order.remove(original);
                let index = self
                    .deck_order
                    .top
                    .iter()
                    .take_while(|m| m.source == source)
                    .count();
                self.deck_order.top.insert(index, Mark { id: original, source });
            } else if cid != "WW_092" {
                self.deck_order.put(original, source, true);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::power::PowerParser;
    use std::path::Path;

    fn deck_card(id: i32, card_id: &str) -> Entity {
        Entity {
            id,
            controller: 1,
            zone: "DECK".into(),
            card_id: card_id.into(),
            ..Default::default()
        }
    }

    #[test]
    fn dredge_moves_original_not_clone_and_duplicate_cards_stay_independent() {
        let db = CardDb::new(Path::new("target/test-fixtures"));
        let mut tr = GameTracker::new(vec![]);
        tr.reset_match();
        let mut parser = PowerParser::new();
        tr.entities.insert(
            9,
            Entity {
                zone: "PLAY".into(),
                ..deck_card(9, "TID_099")
            },
        );
        for (i, cid) in ["CS2_029", "CS2_024", "CS2_024", "CS2_029"]
            .into_iter()
            .enumerate()
        {
            let id = i as i32 + 10;
            tr.entities
                .insert(id, deck_card(id, if i == 3 { cid } else { "" }));
            if i < 3 {
                let mut copy = deck_card(id + 10, cid);
                copy.zone = "SETASIDE".into();
                copy.created_by = 9;
                copy.trace.copy = id;
                tr.entities.insert(id + 10, copy);
            }
        }
        for line in [
            "DebugPrintEntityChoices() - id=3 Player=local ChoiceType=GENERAL CountMin=1 CountMax=1",
            "DebugPrintEntityChoices() -   Source=[entityName=机械狗 id=9 zone=PLAY cardId=TID_099 player=1]",
            "DebugPrintEntityChoices() -   Entities[0]=[entityName=A id=20 zone=SETASIDE]",
            "DebugPrintEntityChoices() -   Entities[1]=[entityName=B id=21 zone=SETASIDE]",
            "DebugPrintEntityChoices() -   Entities[2]=[entityName=B id=22 zone=SETASIDE]",
            "DebugPrintEntitiesChosen() - id=3 Player=local EntitiesCount=1",
            "DebugPrintEntitiesChosen() -   Entities[0]=[entityName=B id=21 zone=SETASIDE]",
        ] {
            parser.parse_line(&format!("GameState.{line}"), &mut tr, &db);
        }
        let snap = tr.snapshot(&db);
        assert_eq!(snap.my_deck_count, 4);
        assert_eq!(
            snap.deck_order.iter().map(|r| r.entity).collect::<Vec<_>>(),
            [11, 10, 12]
        );
        assert_eq!(
            snap.my_deck_remaining
                .iter()
                .find(|c| c.card_id == "CS2_024")
                .unwrap()
                .draw_prob_pct,
            100.
        );
        parser.parse_line(
            "GameState.DebugPrintPower() - SHUFFLE_DECK PlayerID=2",
            &mut tr,
            &db,
        );
        assert_eq!(tr.snapshot(&db).deck_order.len(), 3);
        parser.parse_line(
            "GameState.DebugPrintPower() - TAG_CHANGE Entity=11 tag=ZONE value=HAND",
            &mut tr,
            &db,
        );
        let snap = tr.snapshot(&db);
        assert_eq!(snap.deck_order[0].card.card_id, "CS2_029");
        assert_eq!(snap.deck_order[1].label, "库底");
        parser.parse_line(
            "GameState.DebugPrintPower() - SHUFFLE_DECK PlayerID=1",
            &mut tr,
            &db,
        );
        let snap = tr.snapshot(&db);
        assert!(snap.deck_order.is_empty());
        assert_eq!(snap.my_deck_remaining.iter().map(|c| c.remaining).sum::<i32>(), 3);
        assert!(
            (snap
                .my_deck_remaining
                .iter()
                .map(|c| c.draw_prob_pct)
                .sum::<f32>()
                - 100.)
                .abs()
                < 0.001
        );
    }

    #[test]
    fn sorted_deck_needs_a_complete_list_and_ties_are_not_certain() {
        let db = CardDb::new(Path::new("target/test-fixtures"));
        let mut tr = GameTracker::new(vec![]);
        tr.reset_match();
        tr.entities.insert(
            9,
            Entity {
                zone: "PLAY".into(),
                ..deck_card(9, "SCH_428")
            },
        );
        tr.entities.insert(4, deck_card(4, "CS2_029"));
        tr.entities.insert(5, deck_card(5, "CS2_024"));
        tr.entities.insert(6, deck_card(6, ""));
        let mut parser = PowerParser::new();
        parser.parse_line(
            "GameState.DebugPrintPower() - BLOCK_START BlockType=POWER Entity=9 EffectIndex=0",
            &mut tr,
            &db,
        );
        assert!(tr.snapshot(&db).deck_order.is_empty());
        tr.entities.remove(&6);
        let snap = tr.snapshot(&db);
        assert_eq!(snap.deck_order[0].card.card_id, "CS2_029");
        let mut tied = snap.clone();
        tied.deck_order.clear();
        for c in &mut tied.my_deck_remaining {
            c.cost = 4;
        }
        tr.deck_order.populate(&tr, &mut tied);
        assert!(tied.deck_order.is_empty());
        assert!(tied.my_deck_remaining.iter().all(|c| c.draw_prob_pct == 50.));
        parser.parse_line(
            "GameState.DebugPrintPower() - SHUFFLE_DECK PlayerID=1",
            &mut tr,
            &db,
        );
        assert!(tr.snapshot(&db).deck_order.is_empty());
    }

    #[test]
    fn discovered_card_is_bound_to_new_entity_only_in_same_effect() {
        let db = CardDb::new(Path::new("target/test-fixtures"));
        let mut tr = GameTracker::new(vec![]);
        tr.reset_match();
        tr.entities.insert(4, deck_card(4, "CS2_024"));
        tr.entities.insert(
            8,
            Entity {
                zone: "PLAY".into(),
                ..deck_card(8, "BE_150")
            },
        );
        tr.entities.insert(
            10,
            Entity {
                zone: "SETASIDE".into(),
                created_by: 8,
                ..deck_card(10, "CS2_029")
            },
        );
        let mut parser = PowerParser::new();
        for s in [
            "DebugPrintPower() - BLOCK_START BlockType=POWER Entity=8 EffectIndex=0",
            "DebugPrintEntityChoices() - id=7 ChoiceType=GENERAL",
            "DebugPrintEntityChoices() - Source=[entityName=线圈携载机 id=8 zone=PLAY]",
            "DebugPrintEntityChoices() - Entities[0]=[entityName=火球术 id=10 zone=SETASIDE]",
            "DebugPrintEntitiesChosen() - id=7 EntitiesCount=1",
            "DebugPrintEntitiesChosen() - Entities[0]=[entityName=火球术 id=10 zone=SETASIDE]",
            "DebugPrintPower() - FULL_ENTITY - Creating ID=11 CardID=",
            "DebugPrintPower() - tag=ZONE value=DECK",
            "DebugPrintPower() - tag=CONTROLLER value=1",
            "DebugPrintPower() - tag=COST value=2",
            "DebugPrintPower() - BLOCK_END",
        ] {
            parser.parse_line(&format!("GameState.{s}"), &mut tr, &db);
        }
        let snap = tr.snapshot(&db);
        let next = &snap.deck_order[0];
        assert_eq!(next.entity, 11);
        assert_eq!(next.card.card_id, "CS2_029");
        assert_eq!(next.card.cost, 2);
        assert_eq!(snap.my_deck_count, 2);
        assert!(tr.deck_order.discoveries.is_empty());
    }

    #[test]
    fn inserted_bottom_and_tutor_update_probabilities_by_entity() {
        let db = CardDb::new(Path::new("target/test-fixtures"));
        let mut tr = GameTracker::new(vec![]);
        tr.reset_match();
        let mut parser = PowerParser::new();
        for (id, cid) in [(4, "CS2_029"), (5, "CS2_029"), (6, "CS2_024")] {
            tr.entities.insert(id, deck_card(id, cid));
        }
        tr.entities.insert(
            9,
            Entity {
                zone: "PLAY".into(),
                ..deck_card(9, "WW_041")
            },
        );
        for s in [
            "BLOCK_START BlockType=TRIGGER Entity=9 EffectIndex=0",
            "FULL_ENTITY - Creating ID=101 CardID=",
            "tag=ZONE value=DECK",
            "tag=CONTROLLER value=1",
            "SHOW_ENTITY - Updating Entity=101 CardID=WW_044t",
            "tag=CREATOR value=9",
            "BLOCK_END",
        ] {
            parser.parse_line(&format!("GameState.DebugPrintPower() - {s}"), &mut tr, &db);
        }
        let snap = tr.snapshot(&db);
        assert_eq!(snap.deck_order.len(), 1);
        assert_eq!(snap.deck_order[0].label, "库底");
        assert_eq!(
            snap.my_deck_remaining
                .iter()
                .find(|c| c.card_id == "WW_044t")
                .unwrap()
                .draw_prob_pct,
            0.
        );
        tr.deck_order.put(4, 9, true);
        tr.deck_order.put(6, 9, true);
        parser.parse_line(
            "GameState.DebugPrintPower() - TAG_CHANGE Entity=5 tag=ZONE value=HAND",
            &mut tr,
            &db,
        );
        assert_eq!(tr.snapshot(&db).deck_order[0].entity, 6);
        parser.parse_line(
            "GameState.DebugPrintPower() - TAG_CHANGE Entity=6 tag=ZONE value=GRAVEYARD",
            &mut tr,
            &db,
        );
        assert_eq!(tr.snapshot(&db).deck_order[0].entity, 4);
        tr.reset_match();
        assert!(tr.deck_order.bottom.is_empty() && tr.deck_order.top.is_empty());
    }

    #[test]
    #[ignore = "需要包含探底并随后抽到该牌的 Power.log"]
    fn replay_dredge() {
        use std::io::BufRead;
        let path = std::env::var("HEARTHLEDGER_REPLAY_POWER").unwrap();
        let db = CardDb::new(Path::new("target/release/data"));
        let mut tr = GameTracker::new(vec![]);
        let mut parser = PowerParser::new();
        let mut active = None;
        let mut checks = 0;
        for line in std::io::BufReader::new(std::fs::File::open(path).unwrap())
            .lines()
            .map_while(Result::ok)
        {
            if !line.contains("GameState.") {
                continue;
            }
            let changed = parser.parse_line(&line, &mut tr, &db);
            if !changed {
                continue;
            }
            if let Some(id) = active {
                if tr.entities.get(&id).is_some_and(|e| e.zone == "HAND") {
                    let snap = tr.snapshot(&db);
                    assert!(snap.deck_order.iter().all(|p| p.entity != id));
                    eprintln!(
                        "drawn {} {}, positions left {}",
                        id,
                        tr.entities[&id].name,
                        snap.deck_order.len()
                    );
                    checks += 1;
                    active = None;
                } else if tr.deck_order.top.first().map(|m| m.id) != Some(id) {
                    active = None;
                }
            }
            if line.contains("DebugPrintEntitiesChosen") && !tr.deck_order.top.is_empty() {
                let snap = tr.snapshot(&db);
                let next = &snap.deck_order[0];
                eprintln!(
                    "known {:?}",
                    snap.deck_order
                        .iter()
                        .map(|p| (&p.label, &p.card.name, p.entity))
                        .collect::<Vec<_>>()
                );
                assert_eq!(next.label, "下一张");
                assert_eq!(
                    snap.my_deck_remaining
                        .iter()
                        .find(|c| c.card_id == next.card.card_id)
                        .unwrap()
                        .draw_prob_pct,
                    100.
                );
                active = Some(next.entity);
            }
        }
        assert!(checks > 0);
    }
}
