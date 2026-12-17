use super::{race_cn, Card, CardDb};
use std::collections::HashSet;
#[cfg(test)]
use std::path::Path;
pub const VISIBLE: usize = 6;
const COLUMNS: usize = 3;

// 37.0 官方竞技场轮换，37.2 调整抓取权重。编号来自国服卡牌浏览器的系列列表。
// https://hearthstone.blizzard.com/en-us/news/24301454
fn arena_set(set: &str) -> bool {
    matches!(set, "1994" | "1957" | "1858" | "1892" | "1905" | "1637" | "1941")
}

fn valid_set(c: &Card, arena: bool, format: &str) -> bool {
    if c.set.is_empty() {
        return true;
    }
    if arena {
        arena_set(&c.set)
    } else if format == "FT_STANDARD" {
        matches!(
            c.set.as_str(),
            "1637" | "1941" | "1946" | "1952" | "1957" | "1980" | "1988" | "1994"
        )
    } else {
        true
    }
}

#[derive(Default)]
pub struct CardPreview {
    pub impact: Option<std::rc::Rc<super::impact::Impact>>,
    pub impact_start: usize,
    pub heading: String,
    pub counter: Option<(bool, usize)>,
    pub card: Option<Card>,
    pub effects: Vec<(String, String)>,
    pub related: Vec<Card>,
    pub candidates: Vec<Card>,
    pub source: String,
    pub start: usize,
    wheel: i32,
}
impl CardPreview {
    pub fn counter(left: bool, slot: usize) -> Self {
        Self {
            counter: Some((left, slot)),
            ..Default::default()
        }
    }
    pub fn height(&self) -> f32 {
        if let Some((_, idx)) = self.counter {
            return match idx {
                0 => 158.,
                1 => 266.,
                2 => 214.,
                3 => 340.,
                12 => 355.,
                7 => 125.,
                6 | 8 | 9 | 10 => 268.,
                _ => 210.,
            };
        }
        if self.card.is_none() && self.candidates.is_empty() {
            return 60. + self.effects.len() as f32 * 69.;
        }
        if self.card.is_none() && self.candidates.len() <= COLUMNS {
            417.
        } else if self.candidates.is_empty() {
            396.
        } else {
            752.
        }
    }
    pub fn width(&self) -> f32 {
        if self.counter.is_some() {
            return 268.;
        }
        if self.card.is_none() && self.candidates.is_empty() {
            return 310.;
        }
        if self.card.is_none() {
            724.
        } else if !self.candidates.is_empty() {
            988.
        } else if self.impact.is_some() {
            634.
        } else if !self.effects.is_empty() || !self.related.is_empty() {
            540.
        } else {
            264.
        }
    }
    pub fn can_scroll(&self) -> bool {
        !self.candidates.is_empty()
            || self
                .impact
                .as_ref()
                .is_some_and(|a| a.lines() > super::impact::PAGE)
    }
    pub fn scroll(&mut self, delta: i32) {
        self.wheel += delta;
        let rows = self.wheel / 120;
        self.wheel %= 120;
        if let Some(impact) = &self.impact {
            self.impact_start = self
                .impact_start
                .saturating_add_signed(-2 * rows as isize)
                .min(impact.lines().saturating_sub(super::impact::PAGE));
        }
        let last = self.candidates.len().div_ceil(COLUMNS).saturating_sub(2) * COLUMNS;
        self.start = self
            .start
            .saturating_add_signed(-(rows as isize) * COLUMNS as isize)
            .min(last);
    }
}

fn base_id(id: &str) -> &str {
    id.rsplit_once('_')
        .filter(|(_, year)| year.len() == 4 && year.starts_with("20") && year.parse::<u16>().is_ok())
        .map_or(id, |(base, _)| base)
}
fn is_related(id: &str, other: &Card) -> bool {
    if other.collectible || other.name.is_empty() {
        return false;
    }
    let root = base_id(id).trim_start_matches("CORE_");
    let Some(suffix) = other.id.trim_start_matches("CORE_").strip_prefix(root) else {
        return false;
    };
    let suffix = suffix.trim_start_matches('_');
    let mut chars = suffix.chars();
    matches!(chars.next(), Some('t' | 'T' | 'e' | 'a' | 'b' | 'A' | 'B' | 'C'))
        && chars.all(|c| c.is_ascii_digit())
        && matches!(
            other.card_type.as_str(),
            "MINION" | "SPELL" | "LOCATION" | "ENCHANTMENT" | "WEAPON" | "HERO_POWER"
        )
}

fn discover_clause(text: &str) -> &str {
    text.split_once("发现")
        .map(|(_, s)| s.split(['。', '，', '；', '！']).next().unwrap_or(""))
        .unwrap_or("")
}

fn candidates_for(
    db: &super::InnerDb,
    card: &Card,
    hero: &str,
    arena: bool,
    format: &str,
) -> (Vec<Card>, String) {
    let text = card.clean_text().replace(' ', "");
    let clause = discover_clause(&text);
    if clause.is_empty()
        || clause.contains("牌库")
        || clause.contains("手牌中")
        || clause.contains("本局对战中")
    {
        return (vec![], "候选由实际对局决定".into());
    }
    let cost = clause.split_once("法力值消耗为").and_then(|(_, s)| {
        s.trim_start_matches(['（', '('])
            .split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse::<i32>()
            .ok()
    });
    let race = [
        "BEAST",
        "DRAGON",
        "DEMON",
        "MURLOC",
        "MECHANICAL",
        "ELEMENTAL",
        "PIRATE",
        "UNDEAD",
        "NAGA",
        "TOTEM",
        "QUILBOAR",
        "DRAENEI",
    ]
    .into_iter()
    .find(|race| clause.contains(race_cn(race)));
    let school = [
        ("自然", "NATURE"),
        ("火焰", "FIRE"),
        ("冰霜", "FROST"),
        ("暗影", "SHADOW"),
        ("神圣", "HOLY"),
        ("奥术", "ARCANE"),
        ("邪能", "FEL"),
    ]
    .into_iter()
    .find(|(name, _)| clause.contains(name));
    let kind = if clause.contains("随从") || race.is_some() {
        "MINION"
    } else if clause.contains("法术") || school.is_some() {
        "SPELL"
    } else if clause.contains("武器") {
        "WEAPON"
    } else if clause.contains("地标") {
        "LOCATION"
    } else {
        ""
    };
    if cost.is_none()
        && !["传说", "奥秘", "嘲讽", "亡语", "战吼"]
            .iter()
            .any(|v| clause.contains(v))
        && race.is_none()
        && school.is_none()
        && kind.is_empty()
    {
        return (vec![], "尚无可靠候选记录".into());
    }
    let mut seen = HashSet::new();
    let mut found: Vec<_> = db
        .collectible
        .iter()
        .filter_map(|c| {
            if !valid_set(c, arena, format)
                || c.name == card.name
                || c.name.is_empty()
                || (!kind.is_empty() && c.card_type != kind)
                || (clause.contains("传说") && c.rarity != "LEGENDARY")
                || (clause.contains("奥秘") && !c.has_mechanic("SECRET"))
                || (clause.contains("嘲讽") && !c.has_mechanic("TAUNT"))
                || (clause.contains("亡语") && !c.has_mechanic("DEATHRATTLE"))
                || (clause.contains("战吼") && !c.has_mechanic("BATTLECRY"))
                || cost.is_some_and(|n| {
                    if clause.contains("或更低") {
                        c.cost > n
                    } else if clause.contains("或更高") {
                        c.cost < n
                    } else {
                        c.cost != n
                    }
                })
                || race.is_some_and(|r| {
                    c.race != r && c.race != "ALL" && !c.races.iter().any(|t| t == r || t == "ALL")
                })
                || school.is_some_and(|(_, s)| c.spell_school != s)
            {
                return None;
            }
            if clause.contains("其他职业") || clause.contains("另一职业") {
                if c.matches_class(hero) {
                    return None;
                }
            } else if !clause.contains("任意职业") && !clause.contains("对手") && !c.matches_class(hero)
            {
                return None;
            }
            Some(c)
        })
        .collect();
    found.sort_by(|a, b| {
        a.cost
            .cmp(&b.cost)
            .then(a.name.cmp(&b.name))
            .then(a.id.cmp(&b.id))
    });
    let cards: Vec<_> = found
        .into_iter()
        .filter(|c| seen.insert(c.name.clone()))
        .cloned()
        .collect();
    let label = if cards.is_empty() {
        "暂无匹配记录".into()
    } else if arena {
        "竞技场 37.2 · 按系列与效果推算".into()
    } else {
        "按卡牌效果推算 · 未限定赛季".into()
    };
    (cards, label)
}

impl CardDb {
    pub fn mode_secrets(&self, class: &str, arena: bool, format: &str) -> Vec<Card> {
        let db = self.inner.read().unwrap();
        let mut seen = HashSet::new();
        db.collectible
            .iter()
            .filter(|c| {
                c.has_mechanic("SECRET")
                    && c.card_class == class
                    && valid_set(c, arena, format)
                    && seen.insert(c.name.clone())
            })
            .cloned()
            .collect()
    }
    pub fn opponent_preview(
        &self,
        h: &crate::gamestate::OpponentHandCard,
        hero: &str,
        arena: bool,
        format: &str,
    ) -> CardPreview {
        let clue = &h.clue;
        let known = self.get_by_id(&h.known_id).or_else(|| {
            (!h.known_id.is_empty()).then(|| Card {
                id: h.known_id.clone(),
                name: h.known_name.clone(),
                cost: h.cost,
                ..Default::default()
            })
        });
        let src = self.get_by_id(&clue.source_id);
        let mut view = CardPreview {
            card: known.clone().or_else(|| src.clone()),
            ..Default::default()
        };
        if known.is_none() {
            if clue.forged {
                let db = self.inner.read().unwrap();
                view.candidates = db
                    .collectible
                    .iter()
                    .filter(|c| {
                        c.matches_class(hero)
                            && valid_set(c, arena, format)
                            && (c.has_mechanic("FORGE") || c.text.contains("<b>锻造"))
                    })
                    .cloned()
                    .collect();
                view.candidates.sort_by_key(|c| c.cost);
                view.source = "锻造前可选牌 · 按模式和职业推算".into();
            } else if let Some(card) = &src {
                if clue.rule.starts_with("发现") {
                    let db = self.inner.read().unwrap();
                    (view.candidates, view.source) = candidates_for(&db, card, hero, arena, format);
                    if !arena && format == "FT_STANDARD" {
                        view.source = "标准 · 按职业与效果推算".into();
                    }
                }
            }
        }
        let status = if known.is_some() {
            "已知"
        } else if !view.candidates.is_empty() {
            "候选"
        } else if src.is_some() {
            "来源"
        } else {
            "未知"
        };
        view.heading = format!("第 {} 张 · {status}", h.zone_pos);
        if !view.candidates.is_empty() {
            view.heading.push_str(&format!(" {} 种", view.candidates.len()));
        }
        let age = if clue.replaced {
            "换入".to_owned()
        } else if h.drawn_turn == 0 {
            "起手".to_owned()
        } else {
            format!("第 {} 回合入手", (h.drawn_turn + 1) / 2)
        };
        let origin = if clue.origin.is_empty() {
            if h.is_created {
                "衍生牌 · 来源未公开"
            } else if known.is_some() {
                &h.known_name
            } else {
                "暂无公开来源"
            }
        } else {
            &clue.origin
        };
        view.effects.push((age, origin.into()));
        if !clue.rule.is_empty() {
            view.effects.push(("效果线索".into(), clue.rule.clone()));
        }
        if !clue.changes.is_empty() {
            view.effects.push(("变化记录".into(), clue.changes.clone()));
        }
        if known.is_none() && src.is_some() && view.candidates.is_empty() {
            view.effects
                .push(("左侧为来源卡".into(), "实际牌名尚未公开".into()));
        }
        view
    }

    pub fn secret_preview(&self, secret: &crate::gamestate::ActiveSecret) -> Option<CardPreview> {
        let mut candidates = self.secrets_for_class(&secret.class_id);
        candidates.retain(|c| secret.possible_names.contains(&c.name));
        candidates.sort_by_key(|c| c.cost);
        if candidates.is_empty() {
            return None;
        }
        Some(CardPreview {
            impact: None,
            impact_start: 0,
            heading: String::new(),
            counter: None,
            card: None,
            effects: vec![],
            related: vec![],
            candidates,
            source: format!(
                "第 {} 回合挂出 · 按公开动作推测",
                ((secret.played_turn + 1) / 2).max(1)
            ),
            start: 0,
            wheel: 0,
        })
    }

    pub fn card_preview(&self, card: Card, hero: &str, arena: bool) -> CardPreview {
        let db = self.inner.read().unwrap();
        let text = card.clean_text().replace(' ', "");
        let discover =
            card.has_mechanic("DISCOVER") || card.text.contains("<b>发现") || text.starts_with("发现");
        let choice = card.has_mechanic("CHOOSE_ONE") || text.contains("抉择");
        let mut effects = Vec::new();
        let mut related = Vec::new();
        let mut extra = Vec::new();
        for c in db.all.iter().filter(|c| is_related(&card.id, c)) {
            if c.card_type == "ENCHANTMENT" {
                if !c.text.is_empty() && c.name.chars().any(|x| !x.is_ascii()) {
                    extra.push((c.name.clone(), c.clean_text()));
                }
            } else if !related.iter().any(|a: &Card| a.name == c.name) {
                related.push(c.clone());
            }
        }
        related.sort_by(|a, b| a.id.cmp(&b.id));
        let (candidates, source) = if discover {
            candidates_for(&db, &card, hero, arena, "")
        } else {
            Default::default()
        };
        if discover {
            effects.push(("发现".into(), "从给出的候选中选一张。具体选项以游戏为准。".into()));
        }
        if choice {
            effects.push(("抉择".into(), "打出时选择其中一个效果。".into()));
        }
        for (name, rule) in [
            ("黑暗之赐", "每个候选随从带有额外强化，选中时一并获得。"),
            ("回溯", "可放弃第一次结果，重新结算并接受新结果。"),
            ("延系", "上回合使用过相同随从类型或法术派系的牌时生效。"),
            ("战吼", "从手牌打出时触发。直接召唤通常不会触发。"),
            ("亡语", "随从死亡或对应物件被摧毁时触发。"),
            ("嘲讽", "敌人攻击时必须优先选择具有嘲讽的随从。"),
            ("圣盾", "抵消下一次受到的伤害，随后失去圣盾。"),
            ("突袭", "登场当回合即可攻击敌方随从。"),
            ("吸血", "造成伤害时为己方英雄恢复等量生命值。"),
            ("剧毒", "对随从造成伤害后将其消灭。"),
            ("连击", "本回合此前使用过其他牌时触发。"),
            ("奥秘", "满足触发条件时自动生效。"),
            ("风怒", "每回合可以攻击两次。"),
            ("复生", "首次死亡后以1点生命值重新召唤。"),
            ("潜行", "攻击前不能被敌方直接选为目标。"),
            ("法术伤害", "提高己方伤害性法术造成的伤害。"),
            ("随机", "效果的具体结果由游戏结算时决定。"),
        ] {
            if text.contains(name) {
                effects.push((name.into(), rule.into()));
            }
        }
        if !choice {
            effects.extend(extra);
        }
        CardPreview {
            impact: None,
            impact_start: 0,
            heading: String::new(),
            counter: None,
            card: Some(card),
            effects,
            related,
            candidates,
            source,
            start: 0,
            wheel: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wheel_reaches_all_cards_and_stops_at_both_ends() {
        let db = CardDb::new(Path::new("target/test-fixtures"));
        let mut v = db.card_preview(Default::default(), "MAGE", true);
        v.candidates = vec![Card::default(); 61];
        v.scroll(120);
        assert_eq!(v.start, 0);
        v.scroll(-60);
        assert_eq!(v.start, 0);
        v.scroll(-60);
        assert_eq!(v.start, 3);
        let mut seen = vec![false; 61];
        v.scroll(120);
        for _ in 0..30 {
            for i in seen.iter_mut().skip(v.start).take(VISIBLE) {
                *i = true;
            }
            v.scroll(-120);
        }
        assert!(seen.iter().all(|&v| v));
        assert_eq!(v.start, 57);
        v.scroll(120);
        assert_eq!(v.start, 54);
    }

    #[test]
    fn arena_candidates_obey_official_rotation_class_type_and_cost() {
        let db = CardDb::new(Path::new("target/test-fixtures"));
        let mut source = Card {
            id: "X_001_2026".into(),
            text: "<b>发现</b>一张法力值消耗为（2）的随从牌，召唤一个它的1/2的复制。".into(),
            ..Default::default()
        };
        let mut valid = Card {
            set: "1892".into(),
            id: "C".into(),
            name: "正确".into(),
            cost: 2,
            card_class: "NEUTRAL".into(),
            collectible: true,
            card_type: "MINION".into(),
            ..Default::default()
        };
        let mut wrong = valid.clone();
        wrong.id = "X".into();
        wrong.name = "不符".into();
        wrong.cost = 5;
        let mut other = valid.clone();
        other.id = "Y".into();
        other.name = "异职业".into();
        other.card_class = "MAGE".into();
        let mut spell = valid.clone();
        spell.id = "Z".into();
        spell.name = "法术".into();
        spell.card_type = "SPELL".into();
        valid.race = "BEAST".into();
        let mut rotated = valid.clone();
        rotated.id = "O".into();
        rotated.name = "其他系列".into();
        rotated.set = "1988".into();
        db.replace_cards(vec![valid, wrong, other, spell, rotated, source.clone()], "test");
        let mut hand = crate::gamestate::OpponentHandCard::default();
        hand.zone_pos = 4;
        hand.clue.source_id = source.id.clone();
        hand.clue.rule = "发现一张法力值消耗为（2）的随从牌".into();
        let arena = db.opponent_preview(&hand, "DRUID", true, "FT_WILD");
        assert_eq!(arena.candidates[0].id, "C");
        assert!(arena.heading.contains("候选"));
        let standard = db.opponent_preview(&hand, "DRUID", false, "FT_STANDARD");
        assert_eq!(standard.candidates[0].id, "O");
        assert!(hand.known_id.is_empty());
        let view = db.card_preview(source.clone(), "DRUID", true);
        assert_eq!(view.candidates.len(), 1);
        assert_eq!(view.candidates[0].id, "C");
        source.text = "战吼：<b>发现</b>一张野兽牌。".into();
        assert_eq!(db.card_preview(source, "DRUID", true).candidates.len(), 1);
    }
}
