//! 对手信息分层：实体事实、牌面规则给出的线索、独立的套牌统计。
use crate::carddb::{Card, CardDb};
use crate::gamestate::{DeckCardView, Entity, GameSnapshot, GameTracker, OpponentHandCard};
use serde::Serialize;
use std::collections::HashSet;
pub mod forecast;
#[cfg(test)]
mod tests;

#[derive(Default, Debug, Clone)]
pub struct Trace {
    pub from: i32,
    pub affected: i32,
    pub copy: i32,
    pub returned: bool,
    pub replaced: bool,
    pub coin: bool,
    pub generated: bool,
    pub forged: bool,
    pub changed: bool,
    pub prior_faces: Vec<String>,
    pub original_owner: i32,
    pub from_deck: bool,
    pub adjustments: [Option<i32>; 3],
}

#[derive(Default, Debug, Clone, Serialize)]
pub struct Clue {
    pub source_id: String,
    pub origin: String,
    pub rule: String,
    pub changes: String,
    pub replaced: bool,
    pub returned: bool,
    pub forged: bool,
    pub transformed: bool,
}

impl OpponentHandCard {
    #[cfg(test)]
    pub fn age(&self) -> String {
        if self.is_coin {
            "币".into()
        } else if self.clue.replaced {
            "换".into()
        } else if self.drawn_turn <= 0 {
            "起".into()
        } else {
            ((self.drawn_turn + 1) / 2).to_string()
        }
    }
    pub fn symbol(&self) -> &str {
        if self.clue.forged {
            "锻"
        } else if self.clue.transformed {
            "变"
        } else if self.clue.returned {
            "回"
        } else if !self.known_id.is_empty() {
            "明"
        } else if !self.clue.changes.is_empty() {
            "±"
        } else if !self.clue.rule.is_empty() {
            for (word, short) in [
                ("野兽", "兽"),
                ("龙牌", "龙"),
                ("武器", "武"),
                ("法术", "法"),
                ("奥秘", "秘"),
                ("随从", "随"),
                ("发现", "探"),
            ] {
                if self.clue.rule.contains(word) {
                    return short;
                }
            }
            "推"
        } else if self.is_created {
            "✦"
        } else {
            "?"
        }
    }
    pub fn hover_id(&self) -> String {
        // 悬停过程中实体可能原地变形或被强化，同一位置也要刷新预览。
        format!(
            "opp:{}:{}:{}:{}:{}:{}:{}",
            self.entity_id,
            self.drawn_turn,
            self.known_id,
            self.clue.source_id,
            self.clue.changes,
            self.clue.rule,
            self.clue.origin
        )
    }
}

fn source_rule(text: &str, drawn: bool) -> String {
    let words: &[&str] = if drawn {
        &["抽取", "抽", "发现", "检索"]
    } else {
        &[
            "拼装",
            "发现",
            "随机获取",
            "随机获得",
            "将一张",
            "复制",
            "获取",
            "置入你的手牌",
        ]
    };
    for word in words {
        if let Some((_, rest)) = text.split_once(word) {
            let desc = rest
                .split(['。', '，', '；', '！', '\n'])
                .next()
                .unwrap_or_default();
            return format!("{word}{desc}");
        }
    }
    String::new()
}

// 只沿公开复制关系传播。洗回、变形和锻造会切断原身份，冲突时放弃推断。
fn copied_identity(start: i32, tr: &GameTracker) -> Option<String> {
    let mut pending = vec![start];
    let mut seen = HashSet::new();
    let mut known = None;
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        let Some(e) = tr.entities.get(&id) else { continue };
        if e.trace.changed || e.trace.forged || e.deck.hidden || e.zone == "DECK" {
            continue;
        }
        if !e.card_id.is_empty() {
            if known.is_some_and(|other| other != e.card_id.as_str()) {
                return None;
            }
            known = Some(e.card_id.as_str());
        }
        if e.trace.copy > 0 {
            pending.push(e.trace.copy);
        }
        pending.extend(
            tr.entities
                .values()
                .filter(|other| other.trace.copy == id)
                .map(|other| other.id),
        );
    }
    known.map(str::to_owned)
}

pub fn hand_card(e: &Entity, tr: &GameTracker, db: &CardDb) -> OpponentHandCard {
    let t = &e.trace;
    let generated = e.created_by > 0 || t.copy > 0 || t.generated;
    let src_id = if e.created_by > 0 && !t.returned {
        e.created_by
    } else {
        t.from
    };
    let source = tr
        .entities
        .get(&src_id)
        .filter(|s| !s.card_id.is_empty() && s.id != e.id);
    let mut clue = Clue {
        replaced: t.replaced,
        returned: t.returned,
        forged: t.forged,
        transformed: t.changed,
        ..Default::default()
    };
    let mut known = e.card_id.clone();
    if t.coin && known.is_empty() {
        known = "GAME_005".into();
    }
    let mut changes = vec![];
    if t.returned {
        changes.push("公开回手".to_owned());
    }
    if !t.prior_faces.is_empty() {
        let last = if e.card_id.is_empty() {
            "未知"
        } else if e.name.is_empty() {
            &e.card_id
        } else {
            &e.name
        };
        changes.push(format!("变形 {} → {last}", t.prior_faces.join(" → ")));
    } else if t.changed && !t.forged {
        changes.push("已变形".into());
    }
    if t.forged {
        changes.push("已锻造".into());
    }
    if t.copy > 0 && !t.changed && !t.forged {
        changes.push("复制".into());
    }
    if known.is_empty() && !t.changed && !t.forged {
        if let Some(id) = copied_identity(e.id, tr) {
            known = id;
            changes.push("复制链已公开".into());
        }
    }
    if let Some(s) = source {
        let text = db
            .get_by_id(&s.card_id)
            .map(|c| c.clean_text())
            .unwrap_or_else(|| s.text.clone());
        let rule = source_rule(&text.replace([' ', '&'], ""), !generated);
        if generated || t.returned || !rule.is_empty() {
            clue.source_id = s.card_id.clone();
            let verb = if t.returned {
                "回手"
            } else if generated {
                "生成"
            } else {
                "抽取"
            };
            clue.origin = format!(
                "{verb} · {}",
                if s.name.is_empty() { &s.card_id } else { &s.name }
            );
            if !t.changed && !t.returned {
                clue.rule = rule;
                if generated && s.card_id == "BE_114" {
                    changes.push("来源效果减 2 费".into());
                }
                // 固定产物只使用明确的逐卡规则，不能把卡池只有一项当成揭示。
                if generated && known.is_empty() && !t.forged {
                    known = match s.card_id.trim_start_matches("CORE_") {
                        "EX1_559" => "CS2_029",
                        "AT_031" | "LOE_012" | "CFM_669" | "LOOT_144" | "LOOT_534" | "TRL_504"
                        | "DAL_771" | "TTN_921" | "WW_363" | "VAC_330" | "VAC_460" => "GAME_005",
                        _ => "",
                    }
                    .to_owned();
                }
            }
        }
    }
    let base = db.get_by_id(&known).map(|c| [c.cost, c.attack, c.health]);
    for (i, (kind, value)) in ["费用", "攻击", "生命"]
        .into_iter()
        .zip(t.adjustments)
        .enumerate()
    {
        if let Some(v) = value {
            if let Some(stats) = base {
                if stats[i] != v {
                    changes.push(format!("{kind} {} → {v}", stats[i]));
                }
            } else {
                changes.push(format!("{kind} {v}"));
            }
        }
    }
    clue.changes = changes.join(" · ");
    let known_name = if known.is_empty() {
        String::new()
    } else if known == e.card_id && !e.name.is_empty() {
        e.name.clone()
    } else {
        db.get_by_id(&known)
            .map(|c| c.name)
            .unwrap_or_else(|| known.clone())
    };
    let drawn_by_effect = !generated && !t.returned && !clue.source_id.is_empty();
    OpponentHandCard {
        entity_id: e.id,
        zone_pos: e.zone_pos,
        drawn_turn: e.drawn_turn,
        is_coin: e.is_coin() || known == "GAME_005",
        is_created: generated,
        known_name,
        known_id: known,
        cost: e.cost,
        clue,
        drawn_by_effect,
        seq_index: 0,
    }
}

#[derive(Default)]
pub struct History {
    pub specified: Option<crate::parser::deckstring::DecodedDeck>,
    plays: Vec<Play>,
    pub format: String,
    pub underground: bool,
    pub ranked: bool,
    pub first_player: i32,
}
struct Play {
    entity: i32,
    owner: i32,
    id: String,
    generated: bool,
    original: bool,
    stolen: bool,
    countered: bool,
}
#[derive(Default, Debug, Clone, Serialize)]
pub struct Report {
    pub specified: bool,
    pub originals: Vec<String>,
    pub format: String,
    pub underground: bool,
    pub ranked: bool,
    pub forecast: forecast::Prediction,
}
pub fn row(c: Card, n: i32, generated: bool) -> DeckCardView {
    DeckCardView {
        card_id: c.id,
        name: c.name,
        cost: c.cost,
        card_type: c.card_type,
        rarity: c.rarity,
        created: generated,
        total: n,
        remaining: n,
        draw_prob_pct: 0.,
        ..Default::default()
    }
}
impl History {
    pub fn play(&mut self, e: &Entity) {
        let generated =
            e.created_by > 0 || e.trace.copy > 0 || e.is_coin() || e.trace.coin || e.trace.generated;
        self.plays.push(Play {
            entity: e.id,
            owner: e.controller,
            id: e.card_id.clone(),
            generated,
            original: !generated
                && e.trace.original_owner == e.controller
                && !e.trace.changed
                && !e.trace.forged,
            stolen: e.is_stolen(),
            countered: e.countered,
        });
    }
    pub fn mark_countered(&mut self, eid: i32) {
        if let Some(p) = self.plays.iter_mut().rev().find(|p| p.entity == eid) {
            p.countered = true;
        }
    }
    pub fn reveal(&mut self, e: &Entity) {
        if let Some(p) = self
            .plays
            .iter_mut()
            .rev()
            .find(|p| p.entity == e.id && p.id.is_empty())
        {
            p.id = e.card_id.clone();
            p.generated |= e.is_coin() || e.created_by > 0 || e.trace.copy > 0;
        }
    }
    pub fn populate(&self, s: &mut GameSnapshot, opp: i32, db: &CardDb) {
        s.opponent.format.clone_from(&self.format);
        s.opponent.ranked = self.ranked;
        s.opponent.underground = self.underground;
        let mut seen = HashSet::new();
        for p in self
            .plays
            .iter()
            .rev()
            .filter(|p| p.owner == opp && !p.id.is_empty())
        {
            if p.original && !p.generated && seen.insert(p.entity) {
                s.opponent.originals.push(p.id.clone());
            }
            if let Some(v) = s
                .opp_played_cards
                .iter_mut()
                .find(|v| {
                    v.card_id == p.id
                        && v.created == p.generated
                        && v.stolen == p.stolen
                        && v.countered == p.countered
                })
            {
                v.total += 1;
                v.remaining += 1;
            } else {
                let c = db.get_by_id(&p.id).unwrap_or_else(|| Card {
                    id: p.id.clone(),
                    name: p.id.clone(),
                    ..Default::default()
                });
                let mut r = row(c, 1, p.generated);
                r.stolen = p.stolen;
                r.countered = p.countered;
                s.opp_played_cards.push(r);
            }
        }
        if let Some(deck) = &self.specified {
            s.opponent.specified = true;
            let mut rows: Vec<DeckCardView> = deck
                .cards
                .iter()
                .map(|entry| row(entry.card.clone(), entry.count as i32, false))
                .collect();
            let mut matched = 0;
            for id in &s.opponent.originals {
                if let Some(card) = rows
                    .iter_mut()
                    .find(|c| c.total > 0 && forecast::base(&c.card_id) == forecast::base(id))
                {
                    card.total -= 1;
                    card.remaining -= 1;
                    matched += 1;
                }
            }
            rows.retain(|c| c.total > 0);
            rows.sort_by(|a, b| (a.cost, &a.name).cmp(&(b.cost, &b.name)));
            let conflict = s.opponent.originals.len() - matched;
            s.opponent.forecast = forecast::Prediction {
                title: "指定套牌".into(),
                detail: if conflict > 0 {
                    format!("有 {conflict} 张不匹配 · 含手牌")
                } else {
                    format!("已扣 {matched} 张原牌 · 含手牌")
                },
                rows,
            };
        }
    }
}
