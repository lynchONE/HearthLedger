//! 公开区域与玩家事件的局内统计。绝对计数直接采用最新标签。
use crate::carddb::{Card, CardDb};
use crate::gamestate::{Entity, GameMode, GameSnapshot, GameTracker};
use serde::Serialize;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Progress {
    pub runes: [u8; 3],
    pub lines: Vec<String>,
    pub rune_label: String,
    pub corpses_spent: i32,
    pub healed: i32,
    pub overload_total: i32,
    pub drawn: i32,
    pub elemental_streak: i32,
    pub elementals: i32,
    pub dragons_played: i32,
    pub dragons_summoned: i32,
    pub pirates_summoned: i32,
    pub pirates_played: i32,
    pub librams: i32,
    pub relics: i32,
    pub bunnies: i32,
    pub tendrils: i32,
    pub boars: i32,
    pub skeletons: i32,
    pub treants: i32,
    pub automatons: i32,
    pub earthen: i32,
    pub jade: i32,
    // 第三批扩展计数器指标
    pub combo_played: i32,
    pub other_class_played: i32,
    pub locations_used: i32,
    pub damage_taken_on_turn: i32,
    pub has_ceaseless_expanse: bool,
    pub ceaseless_count: i32,
    #[serde(skip)]
    turn: Option<i32>,
    #[serde(skip)]
    played_elemental: bool,
    #[serde(skip)]
    draw_counter: i32,
}

fn tribe(e: &Entity, data: Option<&Card>, name: &str) -> bool {
    e.race == name
        || e.race == "ALL"
        || data.is_some_and(|c| {
            c.races.iter().any(|r| r == name || r == "ALL") || c.race == name || c.race == "ALL"
        })
}

impl Progress {
    pub fn tag(&mut self, tag: &str, v: i32) {
        match tag {
            "CORPSES_SPENT_THIS_GAME" | "2639" => self.corpses_spent = v,
            "AMOUNT_HEALED_THIS_GAME" => self.healed = v,
            "OVERLOAD_THIS_GAME" => self.overload_total = v,
            "NUM_CARDS_DRAWN_THIS_TURN" => {
                let diff = (v - self.draw_counter).max(0);
                self.drawn += diff;
                self.ceaseless_count += diff;
                self.draw_counter = v;
            }
            "NUM_LOCATIONS_USED_THIS_GAME" => self.locations_used = v,
            "DAMAGE_TAKEN_ON_YOUR_TURN" => self.damage_taken_on_turn = v,
            _ => {}
        }
    }

    pub fn begin_turn(&mut self, turn: i32) {
        if self.turn == Some(turn) {
            return;
        }
        self.turn = Some(turn);
        if !self.played_elemental {
            self.elemental_streak = 0;
        }
        self.played_elemental = false;
    }

    pub fn played(&mut self, e: &Entity, data: Option<&Card>, kind: &str) {
        self.ceaseless_count += 1;
        if data.is_some_and(|c| c.has_mechanic("COMBO")) {
            self.combo_played += 1;
        }
        if kind == "MINION" {
            if tribe(e, data, "ELEMENTAL") {
                self.elementals += 1;
                if !self.played_elemental {
                    self.elemental_streak += 1;
                }
                self.played_elemental = true;
            }
            self.dragons_played += i32::from(tribe(e, data, "DRAGON"));
            self.pirates_played += i32::from(tribe(e, data, "PIRATE"));
        }
        match super::base(&e.card_id) {
            "BOT_283" => self.bunnies += 1,
            "YOG_514" => self.tendrils += 1,
            "REV_943" | "REV_508" | "REV_834" => self.relics += 1,
            "BT_011" | "BT_024" | "BT_025" | "GDB_137" | "GDB_138" | "GDB_139" => self.librams += 1,
            _ => {}
        }
    }

    pub fn summoned(&mut self, e: &Entity, db: &CardDb) {
        let data = db.get_by_id(&e.card_id);
        self.dragons_summoned += i32::from(tribe(e, data.as_ref(), "DRAGON"));
        self.pirates_summoned += i32::from(tribe(e, data.as_ref(), "PIRATE"));
        match super::base(&e.card_id) {
            "TTN_401" => self.automatons += 1,
            "TTN_900t" => self.earthen += 1,
            id if id.starts_with("CFM_712_t") || id.starts_with("JAIL_504tt") => self.jade += 1,
            _ => {}
        }
    }

    pub fn died(&mut self, e: &Entity) {
        self.ceaseless_count += 1;
        match super::base(&e.card_id) {
            "SW_075" => self.boars += 1,
            "REV_845" => self.skeletons += 1,
            _ if e.name == "树人" || e.race == "TREANT" => self.treants += 1,
            _ => {}
        }
    }

    fn include(&mut self, cost: [u8; 3]) {
        for (slot, n) in self.runes.iter_mut().zip(cost) {
            *slot = (*slot).max(n);
        }
    }
    fn label(&mut self, arena: bool) {
        let n = self.runes.iter().sum::<u8>();
        if n > 3 && !arena {
            self.rune_label = "需求冲突".into();
            return;
        }
        self.rune_label = ["血", "冰", "邪"]
            .into_iter()
            .zip(self.runes)
            .map(|(k, v)| k.repeat(v as usize))
            .collect::<String>();
        if !arena {
            self.rune_label.push_str(&"？".repeat((3 - n) as usize));
        }
    }

    pub fn summarize(&mut self) {
        let mut out = vec![];
        if !self.rune_label.is_empty() {
            out.push(format!("符文需求  {}", self.rune_label));
        }
        if self.corpses_spent > 0 {
            out.push(format!("累计消耗尸体  {}", self.corpses_spent));
        }
        if self.elementals > 0 {
            out.push(format!(
                "元素 {} 张 · 连续 {} 回合",
                self.elementals, self.elemental_streak
            ));
        }
        if self.dragons_played + self.dragons_summoned > 0 {
            out.push(format!(
                "龙   打出 {}   召唤 {}",
                self.dragons_played, self.dragons_summoned
            ));
        }
        if self.pirates_played + self.pirates_summoned > 0 {
            out.push(format!(
                "海盗   打出 {}   召唤 {}",
                self.pirates_played, self.pirates_summoned
            ));
        }
        for pair in [
            [("野猪阵亡", self.boars), ("骷髅阵亡", self.skeletons)],
            [("树人阵亡", self.treants), ("青玉召唤", self.jade)],
            [("自动机召唤", self.automatons), ("土灵召唤", self.earthen)],
            [("蹦蹦兔打出", self.bunnies), ("触须打出", self.tendrils)],
            [("圣契打出", self.librams), ("圣物打出", self.relics)],
            [("连击打出", self.combo_played), ("他职业牌", self.other_class_played)],
            [("地标使用", self.locations_used), ("回合自残", self.damage_taken_on_turn)],
        ] {
            let line = pair
                .into_iter()
                .filter(|(_, v)| *v > 0)
                .map(|(k, v)| format!("{k} {v}"))
                .collect::<Vec<_>>()
                .join("   ");
            if !line.is_empty() {
                out.push(line);
            }
        }
        self.lines = out;
    }
}

impl GameTracker {
    pub fn populate_runes(
        &self,
        s: &mut GameSnapshot,
        db: &CardDb,
        deck: &std::collections::HashMap<String, u32>,
    ) {
        if !s.in_match() {
            return;
        }
        let arena = s.mode == GameMode::ArenaMatch;
        for (local, cls, p) in [
            (true, &s.my_class, &mut s.my_stats.progress),
            (false, &s.opp_class, &mut s.opp_stats.progress),
        ] {
            if cls != "DEATHKNIGHT" {
                continue;
            }
            if local {
                for id in deck.keys() {
                    p.include(db.rune_cost(id));
                }
            } else if let Some(specified) = &self.opponent.specified {
                for entry in &specified.cards {
                    p.include(db.rune_cost(&entry.card.id));
                }
            }
            let owner = if local {
                self.local_player_id
            } else {
                3 - self.local_player_id
            };
            for e in self.entities.values().filter(|e| {
                e.trace.original_owner == owner
                    && e.controller == owner
                    && !e.extra_copy()
                    && !e.trace.forged
                    && !e.trace.changed
                    && !e.deck.hidden
                    && !e.card_id.is_empty()
            }) {
                p.include(db.rune_cost(&e.card_id));
                p.include(e.entry.runes);
            }
            if !local {
                for id in &s.opponent.originals {
                    p.include(db.rune_cost(id));
                }
            }
            p.label(arena);
        }
        s.my_stats.progress.summarize();
        s.opp_stats.progress.summarize();
    }
}
