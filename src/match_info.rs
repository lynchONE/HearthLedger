//! 只从公开的对局时钟、场上实体和进度标签构造双方栏。
use crate::gamestate::{DeckCardView, Entity, GameMode, GameSnapshot, GameTracker, PlayerMeta};
use chrono::{Local, NaiveTime, Timelike};
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub timer: bool,
    pub mana: bool,
    pub board: bool,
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
    pub disabled_modes: Vec<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            timer: true,
            mana: true,
            board: true,
            graveyard: true,
            hide_grave_generated: false,
            mechanics: true,
            order: true,
            privacy: false,
            left_cost: false,
            right_cost: false,
            hide_generated: false,
            spent: false,
            keep_trade_order: false,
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
        if options.hide_generated || options.right_cost {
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
}

impl GameTracker {
    pub fn populate_table(&self, s: &mut GameSnapshot) {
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
                    rows.push(BoardRow::new(e));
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
