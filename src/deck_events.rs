//! 牌库里的公开信息跟随实体，离库记录则保留动作发生时的牌面。
use crate::carddb::CardDb;
use crate::gamestate::{DeckCardView, Entity, GameMode, GameSnapshot, GameTracker};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};

#[cfg(test)]
mod tests;

#[derive(Default, Debug, Clone)]
pub struct Trace {
    pub burned: bool,
    pub discarded: bool,
    pub source: i32,
    pub entered: i32,
    pub returned: bool,
    pub trading: bool,
    pub traded: bool,
    pub hidden: bool,
    pub casts: bool,
    pub triggered: bool,
    pub played: bool,
    pub transformed: bool,
    pub original: String,
    pub inferred: String,
    pub plague: bool,
    pub position: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Record {
    #[serde(skip)]
    entity: i32,
    pub card: DeckCardView,
    pub label: &'static str,
    pub source: String,
    pub turn: i32,
    pub inferred: bool,
}

#[derive(Default, Clone, Debug, Serialize)]
pub struct Report {
    pub active: Vec<Record>,
    pub history: Vec<Record>,
    pub plagues: i32,
    pub plagues_cast: i32,
    pub bombs: i32,
    pub endless: bool,
}

impl GameSnapshot {
    pub fn inserts(&self, left: bool) -> &Report {
        if left {
            &self.opp_inserts
        } else {
            &self.my_inserts
        }
    }
}

impl Record {
    pub fn hover_id(&self, left: bool, active: bool) -> String {
        format!(
            "insert:{left}:{active}:{}:{}:{}:{}:{}:{}",
            self.card.card_id, self.card.total, self.turn, self.label, self.inferred, self.source
        )
    }

    pub fn detail(&self, active: bool) -> String {
        let action = match (active, self.label) {
            (true, "抽到施放") => "仍在牌库，正常抽到时自动施放。",
            (false, "已施放") => "抽到时已自动施放。",
            (_, "库顶") => "被置于牌库顶部，多张牌按名称合并。",
            (_, "库底") => "被置于牌库底部，多张牌的顺序未知。",
            (_, "移除") => "从牌库直接进入墓地或被移除，可能是爆牌或摧毁。",
            (_, "爆牌") => "日志确认这张牌被烧毁，未进入手牌。",
            (_, "弃牌") => "日志确认这张牌被弃掉。",
            (_, "拉出") => "随从从牌库直接上场。",
            (_, "入场") => "从牌库直接进入场上或奥秘区。",
            (_, "离手") => "从手牌直接进入墓地或被移除，未见手动出牌动作。",
            (_, "变形") => "在牌库中变形。",
            (_, "洗回") => "已回到牌库。",
            (_, "交易") => "通过交易回到牌库，不计为打出。",
            (_, "揭示") => "牌库中已公开的牌。",
            _ => "对局中加入牌库。",
        };
        let mut detail = action.to_owned();
        if self.inferred {
            detail.push_str("含按效果推断的牌。");
        }
        if !self.source.is_empty() {
            detail.push_str(&format!("来源为{}。", self.source));
        }
        detail
    }
}

#[derive(Default)]
pub struct History {
    records: Vec<(i32, Record)>,
    // 海拉的补牌常为另一个空白实体。仅消费同一方、同一回合的实际疫病触发。
    pending: HashMap<i32, VecDeque<(i32, String)>>,
}

fn base(id: &str) -> &str {
    id.trim_start_matches("CORE_").trim_start_matches("LEG_")
}

fn plague(id: &str) -> bool {
    matches!(base(id), "TTN_450t" | "TTN_450t2" | "TTN_450t3")
}

// 只在看到入库实体时推断固定产物。数量始终来自实体，不能按牌面文字预加。
fn fixed(source: &str) -> Option<&'static str> {
    Some(match base(source) {
        "BOT_511" | "DAL_060" | "DAL_063" | "WON_115" | "MIS_711" | "MIS_308" | "THD_034p" => "BOT_511t",
        "WW_372" => "WW_372t",
        "JAIL_443" => "JAIL_443t",
        "GVG_056" | "WON_114" => "GVG_056t",
        "AT_035" => "AT_035t",
        "LOE_110" => "LOE_110t",
        "LOOT_026" => "LOOT_026e",
        "LOOT_526" => "LOOT_526t",
        "LOOT_106" => "LOOT_106t",
        "TRL_541" | "TRL_541t" => "TRL_541t",
        "DAL_565" | "DAL_582" => "DAL_582t",
        "DRG_036" => "DRG_036t",
        "DRG_320" => "DRG_320t",
        "SCH_307" | "SCH_252" | "SCH_700" | "SCH_701" | "YOP_003" | "YOP_003t" => "SCH_307t",
        "DMF_514" => "DMF_514t",
        "BAR_721" => "BAR_721t",
        "SW_311" => "SW_311t",
        "SW_439" => "SW_439t",
        "SW_097" => "SW_097t",
        "AV_316" | "AV_277" | "AV_316hp" => "AV_316t4",
        "ONY_028" => "ONY_028t",
        "ONY_034" => "ONY_034t",
        "MAW_005" => "MAW_005t",
        "RLK_039" => "RLK_039t",
        "TOY_829" => "TOY_829t",
        "VAC_321" => "VAC_321t",
        "VAC_933" => "VAC_933t",
        "GDB_434" | "GDB_435" | "GDB_445" | "GDB_901" => "GDB_430",
        "TIME_025" | "TIME_026" | "TIME_027" => "TIME_025t",
        "JAIL_386" => "JAIL_386t",
        "JAIL_879" => "JAIL_879t",
        "JAIL_881" => "JAIL_881t",
        _ => return None,
    })
}

impl Entity {
    pub fn deck_id(&self) -> &str {
        if self.card_id.is_empty() && self.zone == "DECK" {
            &self.deck.inferred
        } else {
            &self.card_id
        }
    }

    pub fn extra_copy(&self) -> bool {
        self.created_by > 0
            || self.trace.generated
            || self.trace.copy > 0
            || (self.trace.original_owner > 0 && self.trace.original_owner != self.controller)
    }
}

fn source_name(src: Option<&Entity>) -> String {
    src.map(|s| if s.name.is_empty() { &s.card_id } else { &s.name })
        .cloned()
        .unwrap_or_default()
}

fn face(e: &Entity, db: &CardDb) -> DeckCardView {
    let mut card = DeckCardView::from(e);
    if e.card_id.is_empty() {
        let id = e.deck_id();
        if let Some(c) = db.get_by_id(id) {
            card = crate::opponent::row(c, 1, false);
        } else if !id.is_empty() {
            card.card_id = id.into();
            card.name = id.into();
        } else if e.deck.plague {
            card.name = "疫病（类型未知）".into();
            card.cost = 1;
        } else {
            card.name = "牌名未公开".into();
            card.cost = -1;
        }
    }
    card.created = false; // 分区已有来源标签，右端只显示数量。
    card
}

impl GameTracker {
    pub fn shuffled(&mut self, player: i32) {
        if player == self.local_player_id {
            self.deck_order = Default::default();
        }
        for e in self
            .entities
            .values_mut()
            .filter(|e| e.controller == player && e.zone == "DECK")
        {
            e.deck.hidden = true;
            e.deck.position = None;
        }
    }

    pub fn resolve_insert(&mut self, eid: i32, entered: bool) {
        let e = &self.entities[&eid];
        if e.zone != "DECK" || !matches!(e.controller, 1 | 2) {
            return;
        }
        if entered && e.controller != self.local_player_id {
            let pos = self
                .entities
                .get(&e.deck.source)
                .and_then(|src| crate::deck_order::Order::placement(src, true, e.controller));
            self.entities.get_mut(&eid).unwrap().deck.position = pos;
        }
        let e = &self.entities[&eid];
        if e.deck.transformed || e.deck.returned {
            return;
        }
        let actor = if e.created_by > 0 {
            e.created_by
        } else {
            e.deck.source
        };
        let src = self.entities.get(&actor).map(|s| base(&s.card_id)).unwrap_or("");
        let copy = self
            .entities
            .get(&e.trace.copy)
            .filter(|o| !o.trace.changed && !o.card_id.is_empty() && o.id != eid);
        let mut inferred = copy
            .map(|o| o.card_id.clone())
            .or_else(|| fixed(src).map(str::to_owned))
            .or_else(|| {
                self.entities
                    .get(&actor)
                    .and_then(|s| crate::deck_order::fixed_creation(s, e.controller))
            });
        let is_plague = matches!(src, "TTN_450" | "TTN_454" | "TTN_736" | "TTN_850" | "TTN_850e1");
        if src == "TTN_850e1" && !e.deck.plague {
            let queue = self.deck_events.pending.entry(e.controller).or_default();
            queue.retain(|(t, _)| *t == self.turn);
            inferred = queue.pop_front().map(|(_, id)| id);
        }
        let casts = fixed(src).is_some() || src == "TTN_845";
        let e = self.entities.get_mut(&eid).unwrap();
        e.deck.casts |= casts;
        if let Some(id) = inferred.filter(|_| e.card_id.is_empty()) {
            e.deck.inferred = id;
        }
        e.deck.plague |= is_plague;
        e.trace.generated |= is_plague || !e.deck.inferred.is_empty() || e.trace.copy > 0;
    }

    pub fn cast_on_draw(&mut self, eid: i32, db: &CardDb) {
        let Some(e) = self.entities.get_mut(&eid) else {
            return;
        };
        if e.deck.triggered || !matches!(e.controller, 1 | 2) {
            return;
        }
        e.deck.triggered = true;
        let mut card = face(e, db);
        if card.card_id.is_empty() && !e.deck.inferred.is_empty() {
            if let Some(c) = db.get_by_id(&e.deck.inferred) {
                card = crate::opponent::row(c, 1, false);
            }
        }
        if plague(&card.card_id) || e.deck.plague {
            self.deck_events
                .pending
                .entry(e.controller)
                .or_default()
                .push_back((self.turn, card.card_id.clone()));
        }
        let actor = if e.created_by > 0 {
            e.created_by
        } else {
            e.deck.source
        };
        self.deck_events.records.push((
            e.controller,
            Record {
                entity: eid,
                label: "已施放",
                card,
                inferred: e.card_id.is_empty(),
                turn: (self.turn + 1) / 2,
                source: source_name(self.entities.get(&actor)),
            },
        ));
    }

    pub fn record_exit(&mut self, eid: i32, zone: &str, effect: i32, db: &CardDb) {
        let Some(e) = self.entities.get(&eid) else { return };
        if !matches!(e.controller, 1 | 2) || e.deck.triggered || e.zone == zone {
            return;
        }
        let label = match (e.zone.as_str(), zone) {
            ("DECK", "PLAY") if e.card_type == "MINION" => "拉出",
            ("DECK", "PLAY" | "SECRET") => "入场",
            ("DECK", "GRAVEYARD" | "REMOVEDFROMGAME") if e.deck.burned => "爆牌",
            ("DECK", "GRAVEYARD" | "REMOVEDFROMGAME") => "移除",
            ("HAND", "GRAVEYARD" | "REMOVEDFROMGAME") if e.deck.discarded => "弃牌",
            ("HAND", "GRAVEYARD" | "REMOVEDFROMGAME") if !e.deck.played => "离手",
            _ => return,
        };
        self.deck_events.records.push((
            e.controller,
            Record {
                entity: eid,
                label,
                card: face(e, db),
                turn: (self.turn + 1) / 2,
                inferred: e.card_id.is_empty() && !e.deck.inferred.is_empty(),
                source: source_name(self.entities.get(&effect)),
            },
        ));
    }
}

impl History {
    // BURNED_CARD 紧随离库及 SHOW_ENTITY，不能另外增加一条记录。
    pub fn verify_exit(&mut self, id: i32, burned: bool) {
        let old = if burned { "移除" } else { "离手" };
        if let Some((_, record)) = self.records.iter_mut().rev().find(|(_, r)| r.entity == id) {
            if record.label == old {
                record.label = if burned { "爆牌" } else { "弃牌" };
            }
        }
    }

    pub fn populate(&self, tr: &GameTracker, snap: &mut GameSnapshot, db: &CardDb) {
        if !matches!(snap.mode, GameMode::Constructed | GameMode::ArenaMatch) {
            return;
        }
        let local = tr.local_player_id;
        for e in tr.entities.values().filter(|e| matches!(e.controller, 1 | 2)) {
            let ours = e.controller == local;
            if e.card_id == "TTN_850e1" && e.zone == "PLAY" {
                if ours {
                    snap.opp_inserts.endless = true;
                } else {
                    snap.my_inserts.endless = true;
                }
            }
            if e.zone != "DECK" {
                continue;
            }
            let known = !e.deck_id().is_empty();
            let extra = e.extra_copy();
            let cast = e.deck.casts
                || e.text.starts_with("抽到时施放")
                || plague(e.deck_id())
                || (!known && e.deck.plague);
            if !cast
                && !extra
                && !e.deck.returned
                && !e.deck.transformed
                && (ours || !known && e.deck.position.is_none())
            {
                continue;
            }
            let report = if ours {
                &mut snap.my_inserts
            } else {
                &mut snap.opp_inserts
            };
            report.plagues += i32::from(plague(e.deck_id()) || (!known && e.deck.plague));
            report.bombs += i32::from(base(e.deck_id()) == "BOT_511t");
            let label = if let Some(top) = e.deck.position.filter(|_| !ours) {
                if top {
                    "库顶"
                } else {
                    "库底"
                }
            } else if cast {
                "抽到施放"
            } else if e.deck.transformed {
                "变形"
            } else if e.deck.traded {
                "交易"
            } else if e.deck.returned {
                "洗回"
            } else if extra {
                "加入"
            } else {
                "揭示"
            };
            let actor = if e.deck.returned || e.created_by == 0 {
                e.deck.source
            } else {
                e.created_by
            };
            let source = source_name(tr.entities.get(&actor));
            let inferred = e.card_id.is_empty() && (known || e.deck.plague);
            if let Some(row) = report.active.iter_mut().find(|r| {
                r.label == label && r.card.card_id == e.deck_id() && (known || r.inferred == inferred)
            }) {
                row.card.remaining += 1;
                row.card.total += 1;
                row.inferred |= inferred;
                if !source.is_empty() && !row.source.split('、').any(|s| s == source) {
                    let mut sources: Vec<_> = row.source.split('、').filter(|s| !s.is_empty()).collect();
                    sources.push(&source);
                    sources.sort_unstable();
                    row.source = sources.join("、");
                }
                row.turn = row.turn.max(e.deck.entered);
            } else {
                report.active.push(Record {
                    entity: e.id,
                    card: face(e, db),
                    label,
                    source,
                    inferred,
                    turn: e.deck.entered,
                });
            }
        }
        for r in [&mut snap.my_inserts, &mut snap.opp_inserts] {
            r.active.sort_by(|a, b| {
                (
                    !plague(&a.card.card_id),
                    a.label != "抽到施放",
                    &a.card.name,
                    a.label,
                    &a.card.card_id,
                    a.inferred,
                )
                    .cmp(&(
                        !plague(&b.card.card_id),
                        b.label != "抽到施放",
                        &b.card.name,
                        b.label,
                        &b.card.card_id,
                        b.inferred,
                    ))
            });
        }
        for (owner, record) in self.records.iter().rev() {
            let r = if *owner == local {
                &mut snap.my_inserts
            } else {
                &mut snap.opp_inserts
            };
            r.plagues_cast += i32::from(record.label == "已施放" && plague(&record.card.card_id));
            r.history.push(record.clone());
        }
    }
}
