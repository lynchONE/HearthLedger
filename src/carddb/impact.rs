//! 悬停只查询当前快照，手牌和场上随从以实体区分，牌库按种类和剩余张数合并。
use super::{race_cn, Card, CardDb};
use crate::gamestate::{Entity, GameSnapshot};
use regex::Regex;
use std::sync::OnceLock;

pub const PAGE: usize = 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    Hand,
    Deck,
    Friend,
    Enemy,
    Played,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Target {
    pub zone: Zone,
    pub entity: i32,
    pub card_id: String,
    pub name: String,
    pub position: i32,
    pub count: i32,
    pub cost: i32,
    pub stats: String,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Group {
    pub label: String,
    pub hits: Vec<Target>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Impact {
    pub source: i32,
    pub groups: Vec<Group>,
    pub missing: i32,
}
impl Impact {
    pub fn lines(&self) -> usize {
        self.groups.iter().map(|g| 1 + g.hits.len().max(1)).sum()
    }
    #[cfg(test)]
    pub fn matches(&self, zone: Zone, entity: i32, id: &str) -> bool {
        self.groups.iter().flat_map(|g| &g.hits).any(|h| {
            h.zone == zone
                && if zone == Zone::Hand {
                    h.entity == entity
                } else {
                    h.card_id == id
                }
        })
    }
}

#[derive(Default)]
struct Filter<'a> {
    kind: &'a str,
    race: &'a str,
    school: &'a str,
    mechanic: &'a str,
    min: Option<i32>,
    max: Option<i32>,
    damaged: bool,
    damage_spell: bool,
    keyword: &'a str,
}
impl<'a> Filter<'a> {
    fn from_clause(s: &str) -> Self {
        let mut f = Self::default();
        for race in [
            "BEAST",
            "DRAGON",
            "DEMON",
            "MURLOC",
            "ELEMENTAL",
            "MECHANICAL",
            "NAGA",
            "PIRATE",
            "TOTEM",
            "UNDEAD",
            "DRAENEI",
            "QUILBOAR",
        ] {
            if s.contains(race_cn(race)) {
                f.race = race;
                break;
            }
        }
        for (word, tag) in [
            ("火焰", "FIRE"),
            ("冰霜", "FROST"),
            ("自然", "NATURE"),
            ("奥术", "ARCANE"),
            ("神圣", "HOLY"),
            ("暗影", "SHADOW"),
            ("邪能", "FEL"),
        ] {
            if s.contains(word) {
                f.school = tag;
                break;
            }
        }
        for (word, tag) in [
            ("战吼", "BATTLECRY"),
            ("亡语", "DEATHRATTLE"),
            ("嘲讽", "TAUNT"),
            ("突袭", "RUSH"),
            ("圣盾", "DIVINE_SHIELD"),
            ("连击", "COMBO"),
            ("奥秘", "SECRET"),
            ("法术伤害", "SPELLPOWER"),
        ] {
            if s.contains(word) {
                f.mechanic = tag;
                break;
            }
        }
        f.kind = if s.contains("随从") || !f.race.is_empty() {
            "MINION"
        } else if s.contains("法术") || !f.school.is_empty() || f.mechanic == "SECRET" {
            "SPELL"
        } else if s.contains("武器") {
            "WEAPON"
        } else if s.contains("地标") {
            "LOCATION"
        } else {
            ""
        };
        if let Some((_, cost)) = s.split_once("法力值消耗") {
            if let Some(n) = cost
                .split(|c: char| !c.is_ascii_digit())
                .find(|p| !p.is_empty())
                .and_then(|p| p.parse::<i32>().ok())
            {
                if cost.contains("大于") || cost.contains("或更高") || cost.contains("至少") {
                    f.min = Some(if cost.contains("大于") && !cost.contains("等于") {
                        n + 1
                    } else {
                        n
                    });
                } else if cost.contains("小于") || cost.contains("或更低") || cost.contains("至多") {
                    f.max = Some(if cost.contains("小于") && !cost.contains("等于") {
                        n - 1
                    } else {
                        n
                    });
                } else if cost.starts_with('为') {
                    f.min = Some(n);
                    f.max = Some(n);
                }
            }
        }
        f.damaged = s.contains("受伤");
        f
    }
    fn specific(&self) -> bool {
        !self.kind.is_empty() || !self.mechanic.is_empty() || self.min.is_some() || self.max.is_some()
    }
    fn matches(&self, c: &Card, e: Option<&Entity>, cost: i32) -> bool {
        if !self.kind.is_empty() && c.card_type != self.kind
            || self.min.is_some_and(|n| cost < n)
            || self.max.is_some_and(|n| cost > n)
        {
            return false;
        }
        if !self.school.is_empty() && c.spell_school != self.school {
            return false;
        }
        if !self.race.is_empty()
            && !std::iter::once(&c.race)
                .chain(&c.races)
                .any(|r| r == self.race || r == "ALL")
        {
            return false;
        }
        if !self.mechanic.is_empty() {
            let has = match (self.mechanic, e) {
                ("TAUNT", Some(e)) => e.taunt,
                ("DIVINE_SHIELD", Some(e)) => e.divine_shield,
                ("DEATHRATTLE", Some(e)) => e.deathrattle,
                ("BATTLECRY", Some(e)) => e.battlecry,
                _ => c.has_mechanic(self.mechanic),
            };
            if !has {
                return false;
            }
        }
        if !self.keyword.is_empty() && !c.text.contains(self.keyword) {
            return false;
        }
        if self.damage_spell && !(c.text.contains("造成") && c.text.contains("伤害")) {
            return false;
        }
        !self.damaged || e.is_some_and(|e| e.damage > 0)
    }
}

struct Resolver<'a> {
    db: &'a CardDb,
    s: &'a GameSnapshot,
    spell: bool,
    impact: Impact,
}
impl Resolver<'_> {
    fn collect(&mut self, label: &str, zones: &[Zone], filter: Filter, targeted: bool) {
        let mut hits = vec![];
        for &zone in zones {
            let entities = match zone {
                Zone::Hand => &self.s.my_hand,
                Zone::Friend => &self.s.my_board,
                Zone::Enemy => &self.s.opp_board,
                Zone::Deck | Zone::Played => {
                    let cards = if zone == Zone::Deck {
                        self.impact.missing = self.s.unidentified_deck_count();
                        &self.s.my_deck_remaining
                    } else {
                        self.s.table.all_plays.as_ref().unwrap_or(&self.s.my_played_cards)
                    };
                    for v in cards {
                        let n = if zone == Zone::Deck { v.remaining } else { v.total };
                        if n <= 0 {
                            continue;
                        }
                        let Some(c) = self.db.get_by_id(&v.card_id) else {
                            continue;
                        };
                        if filter.matches(&c, None, v.cost) {
                            hits.push(Target {
                                zone,
                                entity: 0,
                                position: 0,
                                card_id: c.id,
                                name: c.name,
                                count: n,
                                cost: v.cost,
                                stats: String::new(),
                            });
                        }
                    }
                    continue;
                }
            };
            for e in entities {
                if e.id == self.impact.source || e.card_id.is_empty() {
                    continue;
                }
                if zone != Zone::Hand {
                    if e.card_type != "MINION" || e.dormant || e.remaining_health() <= 0 {
                        continue;
                    }
                    if targeted
                        && ((!self.spell && e.untargetable)
                            || (zone == Zone::Enemy && (e.stealth || e.immune))
                            || (self.spell && e.elusive))
                    {
                        continue;
                    }
                }
                let c = self.db.get_by_id(&e.card_id).unwrap_or_else(|| Card {
                    card_type: e.card_type.clone(),
                    race: e.race.clone(),
                    ..Default::default()
                });
                if filter.matches(&c, Some(e), e.cost) {
                    let stats = if zone == Zone::Hand {
                        String::new()
                    } else {
                        format!("{}/{}", e.attack, e.remaining_health())
                    };
                    hits.push(Target {
                        zone,
                        entity: e.id,
                        position: e.zone_pos,
                        card_id: e.card_id.clone(),
                        name: if e.name.is_empty() { c.name } else { e.name.clone() },
                        count: 1,
                        cost: e.cost,
                        stats,
                    });
                }
            }
        }
        if !self
            .impact
            .groups
            .iter()
            .any(|g| g.label == label && g.hits == hits)
        {
            self.impact.groups.push(Group {
                label: label.into(),
                hits,
            });
        }
    }

    fn board(&mut self, label: &str, zones: &[Zone], condition: &str, targeted: bool) {
        self.collect(label, zones, Filter::from_clause(condition), targeted);
    }

    fn known_draws(&mut self, text: &str) {
        if self.s.deck_order.is_empty() || text.contains("对手牌库") || text.contains("对手的牌库") {
            return;
        }
        let bottom = (text.contains("探底") && !text.contains("对手探底"))
            || text.contains("牌库底的")
            || text.contains("牌库底三张");
        let top = text.contains("你牌库顶的")
            || text.contains("你的牌库顶的")
            || (["抽一张牌", "抽两张牌", "抽三张牌", "抽四张牌"]
                .iter()
                .any(|s| text.contains(s))
                && !text.contains("对手")
                && !text.contains("洗入")
                && !text.contains("探底"));
        if !top && !bottom {
            return;
        }
        let hits: Vec<_> = self
            .s
            .deck_order
            .iter()
            .filter(|p| {
                if bottom {
                    p.label == "库底"
                } else {
                    p.label == "下一张"
                }
            })
            .filter(|p| !p.card.card_id.is_empty())
            .map(|p| Target {
                zone: Zone::Deck,
                entity: p.entity,
                card_id: p.card.card_id.clone(),
                name: p.card.name.clone(),
                position: 0,
                count: 1,
                cost: p.card.cost,
                stats: p.label.clone(),
            })
            .collect();
        if !hits.is_empty() {
            self.impact.groups.push(Group {
                label: if bottom {
                    "已知库底 · 不分先后"
                } else {
                    "当前牌库顶"
                }
                .into(),
                hits,
            });
        }
    }
    fn rules(&mut self, c: &Card) {
        // 对目标明确的效果使用专用规则，其余只识别明确的牌面语句。
        use Zone::*;
        let both = &[Friend, Enemy];
        let hand_deck = &[Hand, Deck];
        let text = c.clean_text().replace([' ', '&'], "");
        let text = text.split('@').next().unwrap_or_default();
        let text = text.split("锻造：").next().unwrap_or_default();
        self.known_draws(text);
        // 一张牌可能有多个独立作用范围，不能把不同分句的限制混在一起。
        match c.id.trim_start_matches("CORE_") {
            "TTN_468" => {
                self.collect(
                    "随机减费 · 现有火焰法术",
                    &[Hand],
                    Filter::from_clause("火焰法术"),
                    false,
                );
                self.collect(
                    "抽取候选 · 法术（新抽到的火焰法术也可减费）",
                    &[Deck],
                    Filter::from_clause("法术"),
                    false,
                );
                return;
            }
            "WW_433" => {
                self.collect(
                    "战吼条件 · 其他 3 费手牌",
                    &[Hand],
                    Filter::from_clause("法力值消耗为（3）的牌"),
                    false,
                );
                return;
            }
            "TIME_750" => {
                self.collect(
                    "抽牌条件 · 至少 5 费的随从",
                    &[Hand],
                    Filter::from_clause("法力值消耗至少5的随从"),
                    false,
                );
                self.collect(
                    "满足条件后可抽取 · 随从",
                    &[Deck],
                    Filter::from_clause("随从"),
                    false,
                );
                self.board("伤害可选随从", both, "随从", true);
                return;
            }
            "YOG_501" | "DEEP_019" => {
                self.board("可复制 · 受伤的随从", both, "受伤的随从", true);
                return;
            }
            "WW_380" | "CS2_108" => {
                self.board("可消灭 · 受伤的敌方随从", &[Enemy], "受伤的随从", true);
                if c.id == "WW_380" {
                    self.collect(
                        "发掘联动",
                        hand_deck,
                        Filter {
                            keyword: "发掘",
                            ..Default::default()
                        },
                        false,
                    );
                }
                return;
            }
            "TTN_742" => {
                self.board("可复制 · 友方随从", &[Friend], "随从", true);
                return;
            }
            "WW_346" => {
                self.board("战吼范围 · 所有敌方随从", &[Enemy], "随从", false);
                return;
            }
            "TIME_715" => {
                self.board("每个敌方随从减 1 费", &[Enemy], "随从", false);
                return;
            }
            "TTN_753" => {
                self.board("可选目标 · 随从", both, "随从", true);
                return;
            }
            "CS2_029" | "CS2_024" | "CS2_189" | "EX1_238" => {
                self.board("可选随从 · 也可选英雄", both, "随从", true);
                return;
            }
            "BE_852" => {
                self.collect(
                    "后续打出可复制 · 亡语随从",
                    hand_deck,
                    Filter::from_clause("亡语随从"),
                    false,
                );
                return;
            }
            "BE_731" => {
                self.board("可放在其旁边 · 亡语随从", &[Friend], "亡语随从", false);
                return;
            }
            _ => {}
        }
        static BOARD: OnceLock<Regex> = OnceLock::new();
        let board=BOARD.get_or_init(||Regex::new(r"(?:使|选择|消灭|对|将|沉默|冻结|变形成为|复制|移除|控制|夺取|交换|为|让)(所有|每个|一个|一个其他|一个随机|随机一个|两个随机|两个相邻)((?:其他|随机|受伤的|友方|敌方|具有嘲讽的|嘲讽|亡语|战吼|野兽|恶魔|机械|龙|鱼人|海盗|元素|亡灵|的)*)(随从|角色|敌人|野兽|恶魔|机械|龙|鱼人|海盗|元素|亡灵)").unwrap());
        for clause in text.split(['。', '！', '；']) {
            if clause.contains("你的对手手牌")
                || clause.contains("对手的手牌")
                || clause.contains("对手的牌库")
            {
                continue;
            }
            if let Some((prefix, after)) = clause.split_once("手牌中") {
                let part = after.split(['，', '。']).next().unwrap_or_default();
                let end = [
                    "获得",
                    "置入",
                    "减少",
                    "变为",
                    "的攻击力",
                    "的复制",
                    "在本回合",
                    "法力值消耗减少",
                ]
                .iter()
                .filter_map(|p| part.find(p))
                .min()
                .unwrap_or(part.len());
                let desc = &part[..end];
                let f = Filter::from_clause(desc);
                if (f.specific() || desc.contains("所有牌") || desc.contains("所有卡牌"))
                    && !desc.contains("最高")
                    && !desc.contains("最低")
                    && !desc.contains("使用过")
                {
                    let title = if prefix.contains("如果") || after.starts_with('有') {
                        "手牌条件"
                    } else if clause.contains("随机") || after.contains("一张") {
                        "手牌候选"
                    } else {
                        "影响手牌"
                    };
                    self.collect(&format!("{title} · {desc}"), &[Hand], f, false);
                }
            }
            for part in clause.split(['，', '：']) {
                if let Some((before, after)) = part.split_once("抽") {
                    let f = Filter::from_clause(after);
                    if f.specific()
                        && !before.contains("对手")
                        && !after.contains("最高")
                        && !after.contains("最低")
                        && !after.contains("时")
                        && !after.contains("不是")
                    {
                        self.collect(&format!("抽取候选 · 抽{after}"), &[Deck], f, false);
                    }
                }
                if part.contains("手牌")
                    || part.contains("牌库")
                    || part.starts_with("召唤一个")
                    || part.contains("发现")
                    || part.contains("随机获取")
                {
                    continue;
                }
                if let Some(m) = board.captures(part) {
                    let term = format!("{}{}", &m[2], &m[3]);
                    let zones: &[Zone] = if term.contains("友方") {
                        &[Friend]
                    } else if term.contains("敌") {
                        &[Enemy]
                    } else {
                        both
                    };
                    let random = part.contains("随机");
                    let all = matches!(&m[1], "所有" | "每个");
                    let title = if random {
                        "随机候选"
                    } else if all {
                        "影响范围"
                    } else {
                        "可选随从"
                    };
                    self.board(&format!("{title} · {term}"), zones, &term, !all && !random);
                }
            }
            if let Some((_, after)) = clause
                .split_once("你的牌库中")
                .or_else(|| clause.split_once("你牌库中"))
            {
                let f = Filter::from_clause(after);
                if f.specific() && !after.contains('抽') && !after.contains("最高") && !after.contains("最低")
                {
                    self.collect("牌库关联", &[Deck], f, false);
                }
            }
        }
        if text.contains("你的战吼") || text.contains("你的随从的战吼") || text.contains("你的战吼随从")
        {
            self.collect("战吼联动", hand_deck, Filter::from_clause("战吼随从"), false);
        }
        if text.contains("本局对战")
            && (text.contains("重复") || text.contains("再次施放"))
            && text.contains("使用过")
        {
            let desc = text.split_once("使用过").unwrap().1;
            let f = Filter::from_clause(desc);
            if f.specific() {
                self.collect("已打出的关联牌", &[Played], f, false);
            }
        }
        if c.has_mechanic("MODULAR") || text.contains("磁力") {
            self.collect(
                "磁力 · 机械",
                &[Friend, Hand, Deck],
                Filter::from_clause("机械"),
                false,
            );
        }
        if c.has_mechanic("SPELLPOWER") || text.contains("法术伤害+") {
            self.collect(
                "法术伤害联动",
                hand_deck,
                Filter {
                    kind: "SPELL",
                    damage_spell: true,
                    ..Default::default()
                },
                false,
            );
        }
        if c.has_mechanic("SPELLBURST") || text.contains("法术迸发") {
            self.collect("可触发法术迸发", hand_deck, Filter::from_clause("法术"), false);
        }
        if text.contains("发掘") {
            self.collect(
                "发掘联动",
                hand_deck,
                Filter {
                    keyword: "发掘",
                    ..Default::default()
                },
                false,
            );
        }
    }
}
impl CardDb {
    pub fn impact(&self, s: &GameSnapshot, eid: i32) -> Option<Impact> {
        let card = s.my_hand.iter().find(|e| e.id == eid)?;
        let c = self.get_by_id(&card.card_id)?;
        let mut r = Resolver {
            db: self,
            s,
            spell: c.card_type == "SPELL",
            impact: Impact {
                source: eid,
                groups: vec![],
                missing: 0,
            },
        };
        r.rules(&c);
        (!r.impact.groups.is_empty()).then_some(r.impact)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamestate::DeckCardView;
    use std::path::Path;
    fn card(id: &str, kind: &str, text: &str) -> Card {
        Card {
            id: id.into(),
            name: id.into(),
            card_type: kind.into(),
            text: text.into(),
            ..Default::default()
        }
    }
    fn entity(id: i32, cid: &str, cost: i32) -> Entity {
        Entity {
            id,
            card_id: cid.into(),
            name: cid.into(),
            cost,
            zone_pos: id,
            card_type: "MINION".into(),
            health: 5,
            attack: 3,
            ..Default::default()
        }
    }
    fn db() -> CardDb {
        let db = CardDb::new(Path::new("target/impact-tests"));
        let mut fire = card("flame", "SPELL", "造成3点伤害。");
        fire.spell_school = "FIRE".into();
        let mut beast = card("beast", "MINION", "");
        beast.race = "BEAST".into();
        db.replace_cards(
            vec![
                fire,
                beast,
                card("ice", "SPELL", ""),
                card("TTN_468", "MINION", ""),
                card("WW_433", "MINION", ""),
                card("YOG_501", "MINION", ""),
                card("WW_346", "MINION", ""),
                card("CS2_108", "SPELL", ""),
                card(
                    "test",
                    "MINION",
                    "战吼：抽一张野兽牌。使你手牌中的所有随从牌获得+1/+1。",
                ),
                card("target", "MINION", "战吼：选择一个友方随从，使其获得嘲讽。"),
                card("nothing", "MINION", "战吼：获取一张随机法术牌。"),
                card("dredge", "MINION", "战吼：探底。"),
                card("draw", "SPELL", "抽两张牌。"),
            ],
            "test",
        );
        db
    }

    #[test]
    fn ordinary_draw_and_dredge_show_separate_known_cards() {
        let db = db();
        let mut s = GameSnapshot::default();
        s.my_hand = vec![entity(1, "dredge", 2), entity(2, "draw", 3)];
        for (id, label, cid) in [(10, "下一张", "ice"), (11, "库底", "flame")] {
            s.deck_order.push(crate::deck_order::Positioned {
                entity: id,
                label: label.into(),
                source: "测试".into(),
                card: crate::gamestate::DeckCardView::from(&entity(id, cid, 2)),
            });
        }
        let dredge = db.impact(&s, 1).unwrap();
        assert!(dredge.matches(Zone::Deck, 11, "flame"));
        assert!(!dredge.matches(Zone::Deck, 10, "ice"));
        let draw = db.impact(&s, 2).unwrap();
        assert!(draw.matches(Zone::Deck, 10, "ice"));
        assert!(!draw.matches(Zone::Deck, 11, "flame"));
    }

    #[test]
    fn same_id_is_not_the_same_entity_and_cost_updates() {
        let db = db();
        let mut s = GameSnapshot::default();
        s.my_hand = vec![
            entity(1, "WW_433", 3),
            entity(2, "WW_433", 3),
            entity(3, "ice", 2),
        ];
        let a = db.impact(&s, 1).unwrap();
        assert!(!a.matches(Zone::Hand, 1, "WW_433"));
        assert!(a.matches(Zone::Hand, 2, "WW_433"));
        assert!(!a.matches(Zone::Deck, 0, "WW_433"));
        s.my_hand[1].cost = 2;
        assert!(db.impact(&s, 1).unwrap().groups[0].hits.is_empty());
        s.my_hand.clear();
        assert!(db.impact(&s, 1).is_none());
    }
    #[test]
    fn separate_draw_and_buff_then_scroll() {
        let db = db();
        let mut s = GameSnapshot::default();
        s.my_hand = vec![
            entity(1, "TTN_468", 3),
            entity(2, "flame", 4),
            entity(3, "ice", 2),
        ];
        s.my_deck_remaining = s.my_hand.iter().map(DeckCardView::from).collect();
        s.my_deck_remaining[1].remaining = 2;
        s.my_deck_count = 6;
        let a = db.impact(&s, 1).unwrap();
        assert_eq!(a.groups[0].hits.len(), 1);
        assert_eq!(a.groups[1].hits.len(), 2);
        assert_eq!(a.groups[1].hits[0].count, 2);
        assert_eq!(a.missing, 2);
        assert!(a.matches(Zone::Hand, 2, "flame"));
        assert!(!a.matches(Zone::Hand, 3, "ice"));
        assert!(a.matches(Zone::Deck, 0, "ice"));
        s.my_hand.extend((4..=10).map(|id| entity(id, "flame", 4)));
        let mut v = db.card_preview(db.get_by_id("TTN_468").unwrap(), "WARRIOR", true);
        v.impact = db.impact(&s, 1).map(std::rc::Rc::new);
        assert!(v.can_scroll());
        v.scroll(-1200);
        assert_eq!(v.impact_start + PAGE, v.impact.as_ref().unwrap().lines());
        v.scroll(1200);
        assert_eq!(v.impact_start, 0);
    }
    #[test]
    fn targeted_effects_avoid_stealth_and_aoe_includes_it() {
        let db = db();
        let mut s = GameSnapshot::default();
        s.my_hand = vec![
            entity(1, "YOG_501", 3),
            entity(2, "WW_346", 5),
            entity(3, "CS2_108", 1),
            entity(4, "target", 1),
        ];
        s.my_board = vec![entity(5, "beast", 1)];
        s.my_board[0].damage = 2;
        s.opp_board = (6..=10).map(|id| entity(id, "beast", 1)).collect();
        for e in &mut s.opp_board {
            e.damage = 2;
        }
        s.opp_board[0].damage = 0;
        s.opp_board[1].stealth = true;
        s.opp_board[2].dormant = true;
        s.opp_board[3].elusive = true;
        let hits = |id| {
            db.impact(&s, id).unwrap().groups[0]
                .hits
                .iter()
                .map(|t| t.entity)
                .collect::<Vec<_>>()
        };
        assert_eq!(hits(1), [5, 9, 10]);
        assert_eq!(hits(2), [6, 7, 9, 10]);
        assert_eq!(hits(3), [10]);
        assert_eq!(hits(4), [5]);
    }
    #[test]
    fn clauses_do_not_mix_and_random_generation_is_not_a_target() {
        let db = db();
        let mut s = GameSnapshot::default();
        s.my_hand = vec![entity(1, "test", 3), entity(2, "nothing", 4), entity(3, "ice", 2)];
        s.my_deck_remaining = vec![
            DeckCardView::from(&entity(7, "beast", 3)),
            DeckCardView::from(&entity(8, "ice", 3)),
        ];
        let a = db.impact(&s, 1).unwrap();
        assert!(a.matches(Zone::Deck, 0, "beast"));
        assert!(!a.matches(Zone::Deck, 0, "ice"));
        assert!(a.matches(Zone::Hand, 2, "nothing"));
        assert!(!a.matches(Zone::Hand, 3, "ice"));
        assert!(db.impact(&s, 2).is_none());
    }
}
