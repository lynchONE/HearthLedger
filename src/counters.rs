//! 只消费公开事件。出牌按 PLAY 计，玩家累计标签按最新绝对值覆盖。
use crate::carddb::{race_cn, CardDb};
use crate::gamestate::Entity;
use serde::Serialize;
use std::collections::BTreeMap;
mod progress;
#[cfg(test)]
mod tests_progress;

#[derive(Default, Debug, Clone, Serialize)]
pub struct Counters {
    pub progress: progress::Progress,
    pub attack: i32,
    pub spells: i32,
    pub schools: BTreeMap<String, i32>,
    pub tribes: BTreeMap<String, i32>,
    pub minions: i32,
    pub battlecry: i32,
    pub deathrattle: i32,
    pub weapons: i32,
    pub locations: i32,
    pub secrets: i32,
    pub generated: i32,
    pub dead: i32,
    pub corpses: i32,
    pub excavate: i32,
    pub fatigue: i32,
    pub armor: i32,
    pub powers: i32,
    pub power_damage: i32,
    pub spent: i32,
    pub cards_turn: i32,
    pub drew_turn: i32,
    pub plagues_shuffled: i32,
    pub died_turn: i32,
    pub killed_turn: i32,
    pub overload: i32,
    pub cthun: i32,
    pub broken: i32,
    pub eye: i32,
    pub abilities: u8,
    pub fragments: u8,
    pub cult_stats: Option<(i32, i32)>,
    pub cult: bool,
    pub shattered: bool,
    #[serde(skip)]
    observed_spells: i32,
    #[serde(skip)]
    pub hero_class: String,
}

fn base(id: &str) -> &str {
    id.strip_prefix("CORE_").unwrap_or(id)
}

impl Counters {
    pub fn tag(&mut self, tag: &str, val: i32) {
        self.progress.tag(tag, val);
        match tag {
            "NUM_SPELLS_PLAYED_THIS_GAME" => self.spells = val.max(self.observed_spells),
            "NUM_FRIENDLY_MINIONS_THAT_DIED_THIS_GAME" => self.dead = val,
            "CORPSES" => self.corpses = val,
            "CURRENT_EXCAVATE_TIER" => self.excavate = val,
            "FATIGUE" => self.fatigue = val,
            "ARMOR_GAINED_THIS_GAME" => self.armor = val,
            "NUM_TIMES_HERO_POWER_USED_THIS_GAME" => self.powers = val,
            "NUM_HERO_POWER_DAMAGE_THIS_GAME" => self.power_damage = val,
            "NUM_RESOURCES_SPENT_THIS_GAME" => self.spent = val,
            "NUM_CARDS_PLAYED_THIS_TURN" => self.cards_turn = val,
            "NUM_CARDS_DRAWN_THIS_TURN" => self.drew_turn = val,
            "2898" | "NUM_PLAGUES_SHUFFLED_INTO_OPPONENT_DECK" => self.plagues_shuffled = val,
            "NUM_FRIENDLY_MINIONS_THAT_DIED_THIS_TURN" => self.died_turn = val,
            "NUM_MINIONS_KILLED_THIS_TURN" => self.killed_turn = val,
            "OVERLOAD_OWED" => self.overload = val,
            _ => {}
        }
    }
    pub fn note(&mut self, id: &str) {
        match base(id) {
            "OG_279" | "OG_280" | "WON_135" => self.cult = true,
            "DMF_254" | "DMF_254t3" | "DMF_254t4" | "DMF_254t5" | "DMF_254t7" => self.shattered = true,
            "GDB_142" => self.progress.has_ceaseless_expanse = true,
            _ => {}
        }
    }
    pub fn observe_stats(&mut self, e: &Entity) {
        // OG_279 是增益记录实体。不要把场上受伤、沉默、光环当作全局增益。
        self.note(&e.card_id);
        let id = base(&e.card_id);
        if (id == "OG_279"
            || (matches!(id, "OG_280" | "WON_135") && matches!(e.zone.as_str(), "HAND" | "DECK")))
            && e.health > 0
            && e.attack >= 0
            && (id == "OG_279" || self.cult_stats.is_none())
        {
            self.cult_stats = Some((e.attack, e.health));
        }
    }
    pub fn play(&mut self, e: &Entity, db: &CardDb) {
        self.note(&e.card_id);
        let data = db.get_by_id(&e.card_id);
        let kind = data
            .as_ref()
            .map(|c| c.card_type.as_str())
            .filter(|v| !v.is_empty())
            .unwrap_or(&e.card_type);
        if kind == "HERO_POWER" {
            return;
        }
        self.progress.played(e, data.as_ref(), kind);
        if !self.hero_class.is_empty() {
            let card_cls = data
                .as_ref()
                .map(|c| c.card_class.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(e.card_class.as_str());
            if !card_cls.is_empty()
                && !card_cls.eq_ignore_ascii_case("NEUTRAL")
                && !card_cls.eq_ignore_ascii_case(&self.hero_class)
            {
                self.progress.other_class_played += 1;
            }
        }
        if e.extra_copy() && !e.is_coin() {
            self.generated += 1;
        }
        match kind {
            "MINION" => {
                self.minions += 1;
                self.battlecry += i32::from(e.battlecry);
                self.deathrattle += i32::from(e.deathrattle);
                let races = data.as_ref().map(|c| &c.races).filter(|r| !r.is_empty());
                for race in races
                    .map(Vec::as_slice)
                    .unwrap_or_else(|| std::slice::from_ref(&e.race))
                {
                    let name = race_cn(race);
                    if !name.is_empty() {
                        *self.tribes.entry(name.into()).or_default() += 1;
                    }
                }
            }
            "WEAPON" => self.weapons += 1,
            "LOCATION" => self.locations += 1,
            "SPELL" => {
                self.observed_spells += 1;
                self.spells = self.spells.max(self.observed_spells);
                self.secrets += i32::from(e.secret);
                let school = match data.as_ref().map(|c| c.spell_school.as_str()).unwrap_or("") {
                    "ARCANE" => "奥术",
                    "FIRE" => "火焰",
                    "FROST" => "冰霜",
                    "NATURE" => "自然",
                    "HOLY" => "神圣",
                    "SHADOW" => "暗影",
                    "FEL" => "邪能",
                    _ => "",
                };
                if !school.is_empty() {
                    *self.schools.entry(school.into()).or_default() += 1;
                }
            }
            _ => {}
        }
        match base(&e.card_id) {
            "OG_280" | "WON_135" => self.cthun += 1,
            "DMF_254" => self.broken += 1,
            "BE_013" => self.eye += 1,
            "DMF_254t3" => self.fragments |= 1,
            "DMF_254t4" => self.fragments |= 2,
            "DMF_254t5" => self.fragments |= 4,
            "DMF_254t7" => self.fragments |= 8,
            _ => {}
        }
    }
    pub fn board(&mut self, board: &[Entity]) {
        self.attack = board
            .iter()
            .filter(|c| c.card_type == "MINION" && !c.dormant && !c.cant_attack && c.remaining_health() > 0)
            .map(|c| c.attack.max(0))
            .sum();
    }
    // 只记录已结算的技能来源，避免把选择面板展示的四个选项都计入。
    pub fn ability(&mut self, id: &str) {
        self.abilities |= match base(id) {
            "BE_013t1" => 1,
            "BE_013t2" => 2,
            "BE_013t3" | "BE_013t6" => 4,
            "BE_013t4" => 8,
            _ => 0,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamestate::GameTracker;
    use crate::parser::power::PowerParser;
    use std::path::Path;
    #[test]
    fn revealed_spells_count_once_for_owner_and_reset() {
        let db = CardDb::new(Path::new("target/test-fixtures"));
        let mut t = GameTracker::new(vec![]);
        let mut p = PowerParser::new();
        for line in [
            "CREATE_GAME",
            "Player EntityID=3 PlayerID=2",
            "FULL_ENTITY - Creating ID=45 CardID=",
            "tag=CONTROLLER value=2",
            "tag=ZONE value=HAND",
            "BLOCK_START BlockType=PLAY Entity=[id=45 zone=HAND player=2] EffectCardId=",
            "SHOW_ENTITY - Updating Entity=45 CardID=CS2_029",
            "SHOW_ENTITY - Updating Entity=45 CardID=CS2_029",
            "TAG_CHANGE Entity=3 tag=NUM_SPELLS_PLAYED_THIS_GAME value=1",
            "TAG_CHANGE Entity=3 tag=NUM_FRIENDLY_MINIONS_THAT_DIED_THIS_GAME value=3",
            "TAG_CHANGE Entity=3 tag=NUM_FRIENDLY_MINIONS_THAT_DIED_THIS_GAME value=3",
        ] {
            p.parse_line(&format!("GameState.DebugPrintPower() - {line}"), &mut t, &db);
        }
        let s = t.snapshot(&db);
        assert_eq!(s.opp_stats.spells, 1);
        assert_eq!(s.opp_stats.observed_spells, 1);
        assert_eq!(s.opp_stats.dead, 3);
        assert_eq!(s.my_stats.spells, 0);
        t.reset_match();
        assert!(t.counts.is_empty() && t.unseen_plays.is_empty());
    }
    #[test]
    fn cthun_parts_and_public_buffs() {
        let db = CardDb::new(Path::new("target/test-fixtures"));
        let mut c = Counters::default();
        for id in [
            "DMF_254t3",
            "DMF_254t3",
            "DMF_254t4",
            "DMF_254t5",
            "DMF_254t5t",
            "DMF_254t7",
            "DMF_254",
            "OG_280",
            "WON_135",
        ] {
            c.play(
                &Entity {
                    card_id: id.into(),
                    ..Default::default()
                },
                &db,
            );
        }
        c.observe_stats(&Entity {
            card_id: "OG_279".into(),
            attack: 12,
            health: 10,
            ..Default::default()
        });
        for id in ["BE_013t1", "BE_013t3", "BE_013t6", "BE_013t5"] {
            c.ability(id);
        }
        assert_eq!(c.abilities.count_ones(), 2);
        assert_eq!(c.fragments.count_ones(), 4);
        assert_eq!((c.broken, c.cthun, c.cult_stats), (1, 2, Some((12, 10))));
    }
    #[test]
    fn board_is_not_damage_forecast() {
        let mut c = Counters::default();
        let e = Entity {
            card_type: "MINION".into(),
            attack: 5,
            health: 4,
            exhausted: true,
            ..Default::default()
        };
        c.board(&[
            e.clone(),
            Entity {
                card_type: "LOCATION".into(),
                ..e.clone()
            },
            Entity {
                dormant: true,
                ..e.clone()
            },
            Entity { damage: 4, ..e },
        ]);
        assert_eq!(c.attack, 5);
    }
}
