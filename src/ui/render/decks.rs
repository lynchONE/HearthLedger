//! 两侧同构记牌器（1:1 对照 Firestone `0a30f06` `decktracker-overlay-root` / `deck-list-by-zone` / `deck-zone`）。
//! 固定 26 DIP 卡行高度 + 统一整体滚动容器，绝不压扁行高。
use super::theme::*;
use super::*;
use std::collections::HashMap;
use std::time::Instant;
use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED;

pub mod stats;
mod table;
pub use stats::{collect_counters, counter_detail, draw_counter_icon, CounterBadge};

/// 记牌器控制栏/标题栏/分区点击动作
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelAction {
    Redraw,
    Settings,
    Minimize,
    Close,
    Restore,
    CopyDeck,
    ImportDeck,
}

#[derive(Clone, Copy)]
enum BtnKind {
    Settings,
    Minimize,
    Close,
    Restore,
    CopyDeck,
    ImportDeck,
    ToggleZone(usize),
}

#[derive(Clone, Copy)]
struct ButtonHit {
    rect: D2D_RECT_F,
    kind: BtnKind,
}

pub struct Panel {
    pub impact: Option<std::rc::Rc<crate::carddb::impact::Impact>>,
    pub collection: Option<std::rc::Rc<crate::collection::Collection>>,
    /// 折叠状态：0=牌库 1=手牌 2=其他 3=当前效果 4=战场 5=对手推测/指定 6=墓地 7=预留
    pub folded: [bool; 8],
    pub scroll_y: f32,
    pub max_scroll: f32,
    pub list_top: f32,
    pub list_bottom: f32,
    pub minimized: bool,
    pub cursor: Option<(f32, f32)>,
    pub copied_until: Option<Instant>,
    buttons: Vec<ButtonHit>,
    context: Option<(GameMode, bool)>,
}

impl Default for Panel {
    fn default() -> Self {
        let mut folded = [false; 8];
        folded[6] = true; // 可选墓地区默认折叠
        Self {
            impact: None,
            collection: None,
            folded,
            scroll_y: 0.0,
            max_scroll: 0.0,
            list_top: 0.0,
            list_bottom: 0.0,
            minimized: false,
            cursor: None,
            copied_until: None,
            buttons: Vec::new(),
            context: None,
        }
    }
}

const WINRATE_H: f32 = 24.0;

fn winrate_visible(s: &GameSnapshot, left: bool) -> (bool, bool) {
    if left || !s.in_match() || s.mode == GameMode::ArenaDraft {
        return (false, false);
    }
    let opt = &s.table.options;
    let show_deck = opt.show_deck_winrate && (s.deck_wr.0 + s.deck_wr.1) > 0;
    let show_mu = opt.show_matchup_winrate && (s.matchup_wr.0 + s.matchup_wr.1) > 0;
    (show_deck, show_mu)
}

impl Panel {
    pub fn begin_draw(&mut self) {
        self.buttons.clear();
    }

    pub fn prepare(&mut self, s: &GameSnapshot) {
        let key = (s.mode, s.is_demo);
        if self.context != Some(key) {
            let min = self.minimized;
            let folded = self.folded;
            let collection = self.collection.clone();
            *self = Self {
                context: Some(key),
                minimized: min,
                folded,
                collection,
                ..Default::default()
            };
        }
    }

    pub fn mark_copied(&mut self) {
        self.copied_until = Some(Instant::now() + std::time::Duration::from_millis(1800));
    }

    pub fn is_copied_active(&self) -> bool {
        self.copied_until.is_some_and(|t| Instant::now() < t)
    }

    pub fn hit_button(&self, x: f32, y: f32) -> bool {
        self.buttons
            .iter()
            .any(|b| x >= b.rect.left && x < b.rect.right && y >= b.rect.top && y < b.rect.bottom)
    }

    pub fn click(&mut self, x: f32, y: f32) -> Option<PanelAction> {
        let kind = self
            .buttons
            .iter()
            .rev()
            .find(|b| x >= b.rect.left && x < b.rect.right && y >= b.rect.top && y < b.rect.bottom)
            .map(|b| b.kind)?;
        match kind {
            BtnKind::Settings => Some(PanelAction::Settings),
            BtnKind::Minimize => Some(PanelAction::Minimize),
            BtnKind::Close => Some(PanelAction::Close),
            BtnKind::Restore => Some(PanelAction::Restore),
            BtnKind::CopyDeck => Some(PanelAction::CopyDeck),
            BtnKind::ImportDeck => Some(PanelAction::ImportDeck),
            BtnKind::ToggleZone(slot) => {
                self.folded[slot] = !self.folded[slot];
                self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);
                Some(PanelAction::Redraw)
            }
        }
    }

    pub fn scroll(&mut self, delta: i32) -> bool {
        if self.minimized || self.max_scroll <= 0.5 || delta == 0 {
            return false;
        }
        let step = CARD_STEP * 3.0;
        let next = (self.scroll_y + if delta > 0 { -step } else { step }).clamp(0.0, self.max_scroll);
        if (next - self.scroll_y).abs() < 0.1 {
            return false;
        }
        self.scroll_y = next;
        true
    }

    fn chrome_height(&self, s: &GameSnapshot, left: bool) -> f32 {
        let opt = &s.table.options;
        let draft = s.mode == GameMode::ArenaDraft;
        let mut h = 0.0;
        if opt.show_control_bar || draft {
            h += CONTROL_H;
        }
        if opt.show_title_bar || draft {
            h += TITLE_H;
        }
        let (sd, sm) = winrate_visible(s, left);
        if sd || sm {
            h += WINRATE_H;
        }
        if !draft && s.in_match() && opt.show_dk_runes && opt.mechanics && !rune_label(s, left).is_empty() {
            h += RUNES_H;
        }
        if !draft {
            h += table::height(s);
        }
        h
    }

    pub fn ideal_height(&self, s: &GameSnapshot, left: bool) -> f32 {
        if self.minimized {
            return MIN_ICON_SIZE;
        }
        if !left && s.mode == GameMode::ArenaDraft && !s.arena_draft.hero_rows.is_empty() {
            return CONTROL_H + TITLE_H + SUB_H + CARD_STEP * s.arena_draft.hero_rows.len() as f32 + 2.0;
        }
        let items = build_items(self, s, left);
        let body: f32 = items.iter().map(ListItem::height).sum();
        self.chrome_height(s, left) + body
    }

    fn push_btn(&mut self, x: f32, y: f32, w: f32, h: f32, kind: BtnKind) {
        self.buttons.push(ButtonHit {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            kind,
        });
    }
}

fn rune_label(s: &GameSnapshot, left: bool) -> &str {
    if left {
        &s.opp_stats.progress.rune_label
    } else {
        &s.my_stats.progress.rune_label
    }
}

/// 按视觉宽度截断（ASCII / 中点 / 空格按 0.55 权重计算，避免中英文混排提前截断）
pub(super) fn shorten(s: &str, limit: usize) -> std::borrow::Cow<'_, str> {
    let max_u = limit as f32;
    let cw = |ch: char| -> f32 {
        if ch.is_ascii() || matches!(ch, '·' | '•' | ' ' | '—' | '–') {
            0.52
        } else {
            1.0
        }
    };
    let total: f32 = s.chars().map(cw).sum();
    if total <= max_u {
        return s.into();
    }
    if limit <= 1 {
        return "…".into();
    }
    let budget = (max_u - 0.7).max(0.5);
    let mut acc = 0.0;
    let mut out = String::new();
    for ch in s.chars() {
        let w = cw(ch);
        if acc + w > budget {
            break;
        }
        acc += w;
        out.push(ch);
    }
    out.push('…');
    out.into()
}

enum ListItem {
    Zone {
        slot: usize,
        title: String,
        count: i32,
        folded: bool,
    },
    Sub(&'static str),
    Card {
        card: DeckCardView,
        badges: CardBadges,
        hover_id: String,
        dim: DimKind,
        highlight: u8,
        show_prob: bool,
        right_tag: Option<String>,
    },
    Note(String),
    Curve,
}

const SUB_CARD_H: f32 = 22.0;
const SUB_CARD_STEP: f32 = SUB_CARD_H + 2.0;
const SUB_INDENT: f32 = 30.0;

impl ListItem {
    fn height(&self) -> f32 {
        match self {
            ListItem::Zone { .. } => ZONE_H,
            ListItem::Sub(_) => SUB_H,
            ListItem::Card { card, .. } => {
                if card.sub_card.is_some() {
                    CARD_STEP + SUB_CARD_STEP
                } else {
                    CARD_STEP
                }
            }
            ListItem::Note(_) => 24.0,
            ListItem::Curve => 58.0,
        }
    }
}

fn hand_card_view(e: &crate::gamestate::Entity, show_transformed: bool) -> DeckCardView {
    let mut c = DeckCardView::from(e);
    if show_transformed && e.trace.changed {
        let orig_id = &e.deck.original;
        let orig_name = e.trace.prior_faces.first();
        if (!orig_id.is_empty() && orig_id != &e.card_id) || orig_name.is_some() {
            c.sub_card = Some(Box::new(DeckCardView {
                card_id: orig_id.clone(),
                name: orig_name
                    .cloned()
                    .unwrap_or_else(|| if orig_id.is_empty() { "原牌".into() } else { orig_id.clone() }),
                cost: -2,
                ..Default::default()
            }));
        }
    }
    c
}

fn is_missing_card(panel: &Panel, opt: &crate::match_info::Options, c: &DeckCardView, needed: i32) -> bool {
    opt.show_missing_cards
        && !c.created
        && panel
            .collection
            .as_ref()
            .is_some_and(|coll| coll.is_missing(&c.card_id, needed))
}

fn is_plague_id(id: &str) -> bool {
    matches!(id, "TTN_450t" | "TTN_450t2" | "TTN_450t3" | "BOT_511t")
}

fn impact_highlight(
    panel: &Panel,
    zone: crate::carddb::impact::Zone,
    eid: i32,
    card_id: &str,
    is_hand: bool,
) -> u8 {
    let Some(ref imp) = panel.impact else {
        return 0;
    };
    if is_hand && eid == imp.source {
        return 1;
    }
    for (gi, g) in imp.groups.iter().enumerate() {
        if g.hits
            .iter()
            .any(|t| t.zone == zone && t.card_id == card_id && (t.entity == 0 || eid == 0 || t.entity == eid))
        {
            return if gi == 0 { 2 } else { 3 };
        }
    }
    0
}

fn build_items(panel: &Panel, s: &GameSnapshot, left: bool) -> Vec<ListItem> {
    use crate::carddb::impact::Zone;
    let opt = &s.table.options;
    let mut out = Vec::new();

    // 竞技场选牌 / 大厅视图
    if s.mode == GameMode::ArenaDraft {
        if !s.my_deck_remaining.is_empty() && !panel.folded[0] {
            out.push(ListItem::Curve);
        }
        let cnt = if s.arena_draft.counts_pending() {
            s.my_deck_remaining.len() as i32
        } else {
            s.my_deck_count
        };
        out.push(ListItem::Zone {
            slot: 0,
            title: "牌库中".into(),
            count: cnt,
            folded: panel.folded[0],
        });
        if !panel.folded[0] {
            if s.my_deck_remaining.is_empty() {
                let msg = if !s.arena_draft.team_clicks.is_empty() {
                    "正在核对团队卡牌"
                } else if s.arena_draft.team_preview {
                    "确认团队后同步套牌"
                } else {
                    "等待选择第一张牌"
                };
                out.push(ListItem::Note(msg.into()));
            } else {
                for c in &s.my_deck_remaining {
                    let unknown = s.arena_draft.counts_pending();
                    let dim = if is_missing_card(panel, opt, c, c.total) {
                        DimKind::Missing
                    } else {
                        DimKind::None
                    };
                    out.push(ListItem::Card {
                        card: c.clone(),
                        badges: CardBadges {
                            count: if unknown { 0 } else { c.total },
                            unknown_count: unknown,
                            legendary: c.rarity.eq_ignore_ascii_case("LEGENDARY"),
                            created: c.created,
                            ..Default::default()
                        },
                        hover_id: c.card_id.clone(),
                        dim,
                        highlight: 0,
                        show_prob: false,
                        right_tag: None,
                    });
                }
            }
        }
        return out;
    }

    // 合并模式（Firestone DISPLAY_MODE_GROUPED：当用户关闭 group_by_zone / opp_group_by_zone）
    let group_zone = if left { opt.opp_group_by_zone } else { opt.group_by_zone };
    let darken_used = if left { opt.opp_darken_used_cards } else { opt.darken_used_cards };
    let hl = |zone: Zone, eid: i32, cid: &str, is_hand: bool| -> u8 {
        if opt.highlight_related_cards {
            impact_highlight(panel, zone, eid, cid, is_hand)
        } else {
            0
        }
    };
    if !group_zone {
        if !left {
            for c in &s.my_deck_remaining {
                out.push(ListItem::Card {
                    card: c.clone(),
                    badges: CardBadges {
                        count: c.remaining,
                        legendary: c.rarity.eq_ignore_ascii_case("LEGENDARY"),
                        created: c.created,
                        ..Default::default()
                    },
                    hover_id: c.card_id.clone(),
                    dim: DimKind::None,
                    highlight: hl(Zone::Deck, 0, &c.card_id, false),
                    show_prob: opt.show_draw_prob,
                    right_tag: None,
                });
            }
            for e in &s.my_hand {
                let c = hand_card_view(e, opt.show_transformed_into);
                out.push(ListItem::Card {
                    badges: CardBadges {
                        count: 1,
                        legendary: c.rarity.eq_ignore_ascii_case("LEGENDARY"),
                        created: c.created,
                        transformed: e.trace.changed,
                        stolen: c.stolen,
                        ..Default::default()
                    },
                    hover_id: format!("hand:{}:{}", e.id, c.card_id),
                    highlight: hl(Zone::Hand, e.id, &c.card_id, true),
                    dim: if darken_used { DimKind::Used } else { DimKind::None },
                    card: c,
                    show_prob: false,
                    right_tag: None,
                });
            }
            for c in &s.my_played_cards {
                out.push(ListItem::Card {
                    card: c.clone(),
                    badges: CardBadges {
                        count: c.total,
                        legendary: c.rarity.eq_ignore_ascii_case("LEGENDARY"),
                        created: c.created,
                        stolen: c.stolen,
                        countered: c.countered,
                        ..Default::default()
                    },
                    hover_id: c.card_id.clone(),
                    dim: if darken_used { DimKind::Dim } else { DimKind::None },
                    highlight: hl(Zone::Played, 0, &c.card_id, false),
                    show_prob: false,
                    right_tag: None,
                });
            }
        } else {
            for c in &s.opp_played_cards {
                out.push(ListItem::Card {
                    card: c.clone(),
                    badges: CardBadges {
                        count: c.total,
                        legendary: c.rarity.eq_ignore_ascii_case("LEGENDARY"),
                        created: c.created,
                        stolen: c.stolen,
                        countered: c.countered,
                        ..Default::default()
                    },
                    hover_id: c.card_id.clone(),
                    dim: if darken_used { DimKind::Used } else { DimKind::None },
                    highlight: 0,
                    show_prob: false,
                    right_tag: None,
                });
            }
        }
        return out;
    }

    // ── 0. 发现候选区（Discovery，己方当前 3 选 1 进行中）────────────────────
    if !left && opt.show_discovery_zone && !s.current_choices.is_empty() {
        out.push(ListItem::Zone {
            slot: 7,
            title: "发现候选".into(),
            count: s.current_choices.len() as i32,
            folded: panel.folded[7],
        });
        if !panel.folded[7] {
            for c in &s.current_choices {
                out.push(ListItem::Card {
                    card: c.clone(),
                    badges: CardBadges {
                        count: 1,
                        legendary: c.rarity.eq_ignore_ascii_case("LEGENDARY"),
                        ..Default::default()
                    },
                    hover_id: c.card_id.clone(),
                    dim: DimKind::None,
                    highlight: 1,
                    show_prob: false,
                    right_tag: None,
                });
            }
        }
    }

    // ── 1. 当前效果区（Global / Current Effects）─────────────────────────────
    if opt.show_global_effects {
        let effects: Vec<_> = s
            .raw_field(left)
            .iter()
            .filter(|r| matches!(r.kind, "附加" | "效果"))
            .collect();
        if !effects.is_empty() {
            out.push(ListItem::Zone {
                slot: 3,
                title: "当前效果".into(),
                count: effects.len() as i32,
                folded: panel.folded[3],
            });
            if !panel.folded[3] {
                for r in effects {
                    let mut card = r.card.clone();
                    if r.kind == "附加" && card.cost == 0 {
                        card.cost = -2;
                    }
                    if r.kind == "附加" && !opt.use_enchantment_name && !card.source_name.is_empty() {
                        card.name = card.source_name.clone();
                    }
                    out.push(ListItem::Card {
                        card,
                        badges: CardBadges {
                            count: 1,
                            ..Default::default()
                        },
                        hover_id: r.hover_id(left),
                        dim: DimKind::None,
                        highlight: 0,
                        show_prob: false,
                        right_tag: (!r.stat.is_empty()).then(|| r.stat.clone()),
                    });
                }
            }
        }
    }

    // ── 2. 牌库中（In Deck）─────────────────────────────────────────────────
    let deck_count = if left { s.opp_deck_count } else { s.my_deck_count };
    let inserts = s.inserts(left);
    out.push(ListItem::Zone {
        slot: 0,
        title: "牌库中".into(),
        count: deck_count,
        folded: panel.folded[0],
    });
    if !panel.folded[0] {
        if !left {
            let mut top_cards = Vec::new();
            let mut bot_cards = Vec::new();
            let mut pulled: HashMap<String, i32> = HashMap::new();
            for p in &s.deck_order {
                if p.card.card_id.is_empty() {
                    continue;
                }
                if p.label == "库底" && opt.show_bottom_separately {
                    *pulled.entry(p.card.card_id.clone()).or_default() += 1;
                    bot_cards.push(p);
                } else if p.label != "库底" && opt.show_top_separately {
                    *pulled.entry(p.card.card_id.clone()).or_default() += 1;
                    top_cards.push(p);
                }
            }
            let has_split = !top_cards.is_empty() || !bot_cards.is_empty();
            if !top_cards.is_empty() {
                out.push(ListItem::Sub("牌库顶"));
                for p in top_cards {
                    out.push(ListItem::Card {
                        card: p.card.clone(),
                        badges: CardBadges {
                            count: 1,
                            legendary: p.card.rarity.eq_ignore_ascii_case("LEGENDARY"),
                            top: true,
                            dredged: p.source.contains("探底"),
                            ..Default::default()
                        },
                        hover_id: format!("order:{}:{}", p.entity, p.card.card_id),
                        dim: DimKind::None,
                        highlight: hl(Zone::Deck, p.entity, &p.card.card_id, false),
                        show_prob: false,
                        right_tag: None,
                    });
                }
            }
            let mut middle: Vec<(DeckCardView, bool)> = Vec::new();
            for c in &s.my_deck_remaining {
                let take = pulled.get_mut(&c.card_id).map(|v| {
                    let t = (*v).min(c.remaining);
                    *v -= t;
                    t
                }).unwrap_or(0);
                let rem = c.remaining - take;
                if rem > 0 {
                    let mut view = c.clone();
                    view.remaining = rem;
                    let is_plague = is_plague_id(&view.card_id)
                        || inserts.active.iter().any(|r| r.card.card_id == view.card_id && r.label == "抽到施放");
                    middle.push((view, is_plague));
                }
            }
            if opt.show_plagues_on_top {
                middle.sort_by_key(|(c, p)| (!*p, c.cost));
            }
            if has_split && (!middle.is_empty() || !s.spent_rows().is_empty()) {
                out.push(ListItem::Sub("牌库中"));
            }
            for (c, _) in middle {
                let dim = if is_missing_card(panel, opt, &c, c.total) {
                    DimKind::Missing
                } else {
                    DimKind::None
                };
                out.push(ListItem::Card {
                    badges: CardBadges {
                        count: c.remaining,
                        legendary: c.rarity.eq_ignore_ascii_case("LEGENDARY"),
                        created: c.created,
                        stolen: c.stolen,
                        ..Default::default()
                    },
                    hover_id: c.card_id.clone(),
                    dim,
                    highlight: hl(Zone::Deck, 0, &c.card_id, false),
                    show_prob: opt.show_draw_prob,
                    card: c,
                    right_tag: None,
                });
            }
            let unknown = s.unidentified_deck_count();
            if unknown > 0 && opt.show_unknown_cards {
                out.push(ListItem::Note(format!("还有 {unknown} 张未识别")));
            }
            for c in s.spent_rows() {
                out.push(ListItem::Card {
                    card: c.clone(),
                    badges: CardBadges {
                        count: 1,
                        legendary: c.rarity.eq_ignore_ascii_case("LEGENDARY"),
                        ..Default::default()
                    },
                    hover_id: c.card_id.clone(),
                    dim: DimKind::Dim,
                    highlight: 0,
                    show_prob: false,
                    right_tag: None,
                });
            }
            if !bot_cards.is_empty() {
                out.push(ListItem::Sub("牌库底"));
                for p in bot_cards {
                    out.push(ListItem::Card {
                        card: p.card.clone(),
                        badges: CardBadges {
                            count: 1,
                            legendary: p.card.rarity.eq_ignore_ascii_case("LEGENDARY"),
                            bottom: true,
                            ..Default::default()
                        },
                        hover_id: format!("order:{}:{}", p.entity, p.card.card_id),
                        dim: DimKind::None,
                        highlight: hl(Zone::Deck, p.entity, &p.card.card_id, false),
                        show_prob: false,
                        right_tag: None,
                    });
                }
            }
            if deck_count == 0 && s.spent_rows().is_empty() && s.deck_order.is_empty() {
                out.push(ListItem::Note("牌库已空".into()));
            }
        } else {
            // 对手牌库中：展示公开洗入/疫病/炸弹/回库牌（按库顶/牌库中/库底分段）
            let top: Vec<_> = inserts.active.iter().filter(|r| r.label == "库顶").collect();
            let bot: Vec<_> = inserts.active.iter().filter(|r| r.label == "库底").collect();
            let mid: Vec<_> = inserts
                .active
                .iter()
                .filter(|r| r.label != "库顶" && r.label != "库底")
                .collect();
            let has_split = (!top.is_empty() && opt.show_top_separately)
                || (!bot.is_empty() && opt.show_bottom_separately);
            if opt.show_top_separately && !top.is_empty() {
                out.push(ListItem::Sub("牌库顶"));
                for r in top {
                    out.push(insert_card_item(r, left, true, true, false));
                }
            }
            if has_split && !mid.is_empty() {
                out.push(ListItem::Sub("牌库中"));
            }
            for r in mid {
                out.push(insert_card_item(r, left, true, false, false));
            }
            if opt.show_bottom_separately && !bot.is_empty() {
                out.push(ListItem::Sub("牌库底"));
                for r in bot {
                    out.push(insert_card_item(r, left, true, false, true));
                }
            }
            if inserts.active.is_empty() {
                if deck_count == 0 {
                    out.push(ListItem::Note("牌库已空".into()));
                }
            }
        }
    }

    // ── 可选：对手套牌推测 / 用户指定对手套牌 ───────────────────────────────
    if left && !s.opponent.forecast.title.is_empty() {
        let fc = &s.opponent.forecast;
        let cnt = if s.opponent.specified {
            fc.rows.iter().map(|c| c.total).sum()
        } else {
            fc.rows.len() as i32
        };
        out.push(ListItem::Zone {
            slot: 5,
            title: fc.title.clone(),
            count: cnt,
            folded: panel.folded[5],
        });
        if !panel.folded[5] {
            if !fc.detail.is_empty() {
                out.push(ListItem::Note(fc.detail.clone()));
            }
            for c in fc.rows.iter().take(12) {
                out.push(ListItem::Card {
                    card: c.clone(),
                    badges: CardBadges {
                        count: c.total,
                        legendary: c.rarity.eq_ignore_ascii_case("LEGENDARY"),
                        ..Default::default()
                    },
                    hover_id: c.card_id.clone(),
                    dim: DimKind::None,
                    highlight: 0,
                    show_prob: opt.show_draw_prob || c.draw_prob_pct > 0.0,
                    right_tag: None,
                });
            }
        }
    }

    // ── 3. 手牌中（In Hand）─────────────────────────────────────────────────
    let hand_count = if left { s.opp_hand.len() } else { s.my_hand.len() } as i32;
    out.push(ListItem::Zone {
        slot: 1,
        title: "手牌中".into(),
        count: hand_count,
        folded: panel.folded[1],
    });
    if !panel.folded[1] {
        if !left {
            let mut my_rows: Vec<(i32, bool, DeckCardView)> = s
                .my_hand
                .iter()
                .map(|e| (e.id, e.trace.changed, hand_card_view(e, opt.show_transformed_into)))
                .collect();
            if !opt.sort_hand_by_zone_order {
                my_rows.sort_by(|a, b| (a.2.cost, &a.2.name).cmp(&(b.2.cost, &b.2.name)));
            }
            for (eid, changed, c) in my_rows {
                out.push(ListItem::Card {
                    badges: CardBadges {
                        count: 1,
                        legendary: c.rarity.eq_ignore_ascii_case("LEGENDARY"),
                        created: c.created,
                        transformed: changed,
                        stolen: c.stolen,
                        ..Default::default()
                    },
                    hover_id: format!("hand:{}:{}", eid, c.card_id),
                    dim: DimKind::None,
                    highlight: hl(Zone::Hand, eid, &c.card_id, true),
                    show_prob: false,
                    card: c,
                    right_tag: None,
                });
            }
        } else {
            let mut hidden = 0usize;
            let mut opp_rows: Vec<(DeckCardView, bool, bool, String)> = Vec::new();
            for h in &s.opp_hand {
                if !h.known_id.is_empty() {
                    let name = if !h.known_name.is_empty() {
                        h.known_name.clone()
                    } else if h.is_coin {
                        "幸运币".into()
                    } else {
                        h.known_id.clone()
                    };
                    let c = DeckCardView {
                        card_id: h.known_id.clone(),
                        name,
                        cost: h.cost,
                        rarity: String::new(),
                        card_type: String::new(),
                        remaining: 1,
                        total: 1,
                        draw_prob_pct: 0.0,
                        created: h.is_created,
                        ..Default::default()
                    };
                    opp_rows.push((c, h.is_created, h.clue.transformed, h.hover_id()));
                } else {
                    hidden += 1;
                }
            }
            if !opt.opp_sort_hand_by_zone_order {
                opp_rows.sort_by(|a, b| (a.0.cost, &a.0.name).cmp(&(b.0.cost, &b.0.name)));
            }
            for (c, is_created, transformed, hover_id) in opp_rows {
                out.push(ListItem::Card {
                    card: c,
                    badges: CardBadges {
                        count: 1,
                        created: is_created,
                        transformed,
                        ..Default::default()
                    },
                    hover_id,
                    dim: DimKind::None,
                    highlight: 0,
                    show_prob: false,
                    right_tag: None,
                });
            }
            if hidden > 0 && opt.show_unknown_cards {
                out.push(ListItem::Note(format!("未知手牌 ×{hidden}")));
            }
        }
    }

    // ── 4. 战场（可选，默认关闭）───────────────────────────────────────────
    if opt.board {
        let board_items: Vec<_> = s
            .field(left)
            .iter()
            .filter(|r| !matches!(r.kind, "附加" | "效果"))
            .filter(|r| opt.show_hero_power || r.kind != "技能")
            .collect();
        if !board_items.is_empty() {
            out.push(ListItem::Zone {
                slot: 4,
                title: "战场".into(),
                count: board_items.len() as i32,
                folded: panel.folded[4],
            });
            if !panel.folded[4] {
                let dim = if darken_used { DimKind::Used } else { DimKind::None };
                for r in board_items {
                    out.push(ListItem::Card {
                        card: r.card.clone(),
                        badges: CardBadges {
                            count: 1,
                            legendary: r.card.rarity.eq_ignore_ascii_case("LEGENDARY"),
                            created: r.card.created,
                            ..Default::default()
                        },
                        hover_id: r.hover_id(left),
                        dim,
                        highlight: 0,
                        show_prob: false,
                        right_tag: (!r.stat.is_empty()).then(|| r.stat.clone()),
                    });
                }
            }
        }
    }

    // ── 5. 其他（Other：合并已打出与非手动去向，整区变暗，靠双框图标区分）─────
    let played = if left { &s.opp_played_cards } else { &s.my_played_cards };
    let grave = if left { &s.opp_graveyard } else { &s.my_graveyard };
    let other_count: i32 = played.iter().map(|c| c.total).sum::<i32>()
        + inserts.history.iter().map(|r| r.card.total).sum::<i32>();
    out.push(ListItem::Zone {
        slot: 2,
        title: "其他".into(),
        count: other_count,
        folded: panel.folded[2],
    });
    if !panel.folded[2] {
        let dim = if darken_used { DimKind::Used } else { DimKind::None };
        let mut combined: Vec<ListItem> = Vec::new();
        for c in played {
            let in_grave = grave.iter().any(|g| g.card_id == c.card_id && g.created == c.created);
            combined.push(ListItem::Card {
                badges: CardBadges {
                    count: c.total,
                    legendary: c.rarity.eq_ignore_ascii_case("LEGENDARY"),
                    created: c.created,
                    stolen: c.stolen,
                    countered: c.countered,
                    graveyard: in_grave,
                    ..Default::default()
                },
                hover_id: c.card_id.clone(),
                dim,
                highlight: if left {
                    0
                } else {
                    hl(Zone::Played, 0, &c.card_id, false)
                },
                show_prob: false,
                card: c.clone(),
                right_tag: None,
            });
        }
        for r in &inserts.history {
            if opt.hide_generated && r.card.created {
                continue;
            }
            let burned = r.label == "爆牌";
            let discarded = r.label == "弃牌";
            let transformed = r.label == "变形";
            let in_grave = matches!(r.label, "移除" | "离手" | "已施放");
            combined.push(ListItem::Card {
                card: r.card.clone(),
                badges: CardBadges {
                    count: r.card.total,
                    legendary: r.card.rarity.eq_ignore_ascii_case("LEGENDARY"),
                    created: r.card.created,
                    burned,
                    discarded,
                    transformed,
                    graveyard: in_grave,
                    ..Default::default()
                },
                hover_id: r.hover_id(left, false),
                dim,
                highlight: 0,
                show_prob: false,
                right_tag: None,
            });
        }
        if (left && opt.left_cost) || (!left && opt.right_cost) {
            combined.sort_by(|a, b| match (a, b) {
                (ListItem::Card { card: ca, .. }, ListItem::Card { card: cb, .. }) => {
                    (ca.cost, &ca.name).cmp(&(cb.cost, &cb.name))
                }
                _ => std::cmp::Ordering::Equal,
            });
        }
        if opt.show_generated_separate_zone {
            let mut orig = Vec::new();
            let mut gen = Vec::new();
            for item in combined {
                let is_gen = matches!(&item, ListItem::Card { card, .. } if card.created);
                if is_gen {
                    gen.push(item);
                } else {
                    orig.push(item);
                }
            }
            if !orig.is_empty() && !gen.is_empty() {
                out.push(ListItem::Sub("原牌"));
                out.extend(orig);
                out.push(ListItem::Sub("衍生 / 生成"));
                out.extend(gen);
            } else {
                out.extend(orig);
                out.extend(gen);
            }
        } else {
            out.extend(combined);
        }
    }

    // ── 6. 墓地（可选独立分区，默认关闭）───────────────────────────────────
    if opt.graveyard {
        let rows = s.graveyard(left);
        if !rows.is_empty() {
            out.push(ListItem::Zone {
                slot: 6,
                title: "墓地".into(),
                count: rows.iter().map(|c| c.total).sum(),
                folded: panel.folded[6],
            });
            if !panel.folded[6] {
                let dim = if darken_used { DimKind::Used } else { DimKind::None };
                for c in rows {
                    out.push(ListItem::Card {
                        card: c.clone(),
                        badges: CardBadges {
                            count: c.total,
                            legendary: c.rarity.eq_ignore_ascii_case("LEGENDARY"),
                            created: c.created,
                            graveyard: true,
                            ..Default::default()
                        },
                        hover_id: c.card_id.clone(),
                        dim,
                        highlight: 0,
                        show_prob: false,
                        right_tag: None,
                    });
                }
            }
        }
    }

    out
}

fn insert_card_item(
    r: &crate::deck_events::Record,
    left: bool,
    active: bool,
    top: bool,
    bottom: bool,
) -> ListItem {
    ListItem::Card {
        card: r.card.clone(),
        badges: CardBadges {
            count: r.card.total,
            legendary: r.card.rarity.eq_ignore_ascii_case("LEGENDARY"),
            created: r.card.created || r.label == "抽到施放",
            transformed: r.label == "变形",
            top,
            bottom,
            ..Default::default()
        },
        hover_id: r.hover_id(left, active),
        dim: DimKind::None,
        highlight: 0,
        show_prob: false,
        right_tag: None,
    }
}

/// 顶部 `30 DIP` 控制栏（decktracker-control-bar.component.scss）
fn draw_control_bar(rt: &ID2D1RenderTarget, res: &D2dResources, panel: &mut Panel, w: f32) -> f32 {
    let cur = panel.cursor;
    fill_rect(rt, 0.0, 0.0, w, CONTROL_H, c7());
    // 左侧菱形火焰微标 + 字标 HEARTHLEDGER（#9fb6d7）
    let lx = 14.0;
    let ly = 15.0;
    draw_line(rt, (lx, ly - 6.0), (lx + 5.0, ly), 1.5, c1());
    draw_line(rt, (lx + 5.0, ly), (lx, ly + 6.0), 1.5, c1());
    draw_line(rt, (lx, ly + 6.0), (lx - 5.0, ly), 1.5, c1());
    draw_line(rt, (lx - 5.0, ly), (lx, ly - 6.0), 1.5, c1());
    fill_circle(rt, lx, ly, 1.8, gold());
    let brand_w = (w - 116.0).max(20.0);
    let brand = if brand_w < 86.0 { "HL" } else { "HEARTHLEDGER" };
    draw_text(rt, &res.font_wordmark, brand, 24.0, 0.0, brand_w, CONTROL_H, c1());

    // 右侧三个 30×30 扁平按钮：设置、最小化、关闭
    let bw = 30.0;
    let close_x = w - bw;
    let min_x = close_x - bw;
    let set_x = min_x - bw;

    // 设置
    if set_x > 40.0 {
        let h = pt_in(cur, set_x, 0.0, bw, CONTROL_H);
        if h {
            fill_rect(rt, set_x, 0.0, bw, CONTROL_H, c4());
        }
        draw_gear_icon(rt, set_x + bw * 0.5, CONTROL_H * 0.5, c1());
        panel.push_btn(set_x, 0.0, bw, CONTROL_H, BtnKind::Settings);
    }
    // 最小化
    {
        let h = pt_in(cur, min_x, 0.0, bw, CONTROL_H);
        if h {
            fill_rect(rt, min_x, 0.0, bw, CONTROL_H, c4());
        }
        let cx = min_x + bw * 0.5;
        let cy = CONTROL_H * 0.5 + 2.0;
        draw_line(rt, (cx - 5.0, cy), (cx + 5.0, cy), 1.5, c1());
        panel.push_btn(min_x, 0.0, bw, CONTROL_H, BtnKind::Minimize);
    }
    // 关闭
    {
        let h = pt_in(cur, close_x, 0.0, bw, CONTROL_H);
        let fg = if h {
            fill_rect(rt, close_x, 0.0, bw, CONTROL_H, c1());
            c6()
        } else {
            c1()
        };
        let cx = close_x + bw * 0.5;
        let cy = CONTROL_H * 0.5;
        draw_line(rt, (cx - 4.5, cy - 4.5), (cx + 4.5, cy + 4.5), 1.5, fg);
        draw_line(rt, (cx - 4.5, cy + 4.5), (cx + 4.5, cy - 4.5), 1.5, fg);
        panel.push_btn(close_x, 0.0, bw, CONTROL_H, BtnKind::Close);
    }
    CONTROL_H
}

/// 标题与牌数栏（decktracker-title-bar + deck-name + cards-recap，高 30 DIP）
fn draw_title_bar(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    tiles: &mut TileRenderer<'_>,
    s: &GameSnapshot,
    left: bool,
    w: f32,
    y: f32,
) -> f32 {
    let cur = tiles.panel.cursor;
    let draft = s.mode == GameMode::ArenaDraft;
    let recap_w = RECAP_W.min((w * 0.52).floor());
    let item_w = recap_w * 0.5;
    let name_w = (w - recap_w).max(50.0);

    // 左侧：套牌名（bg #07081f）与右侧双计数方块共用单像素 1px #9fb6d7 外框与竖线
    fill_rect(rt, 0.0, y, name_w, TITLE_H, c7());

    let raw_name = if draft {
        if s.arena_draft.hero_name.is_empty() {
            "竞技场套牌".to_string()
        } else {
            format!("竞技场 · {}", s.arena_draft.hero_name)
        }
    } else if left {
        if s.table.options.privacy || s.opp_name.is_empty() {
            if s.opp_class_cn.is_empty() {
                "对手套牌".to_string()
            } else {
                format!("对手 · {}", s.opp_class_cn)
            }
        } else {
            s.opp_name.clone()
        }
    } else if !s.my_deck_name.is_empty() {
        s.my_deck_name.clone()
    } else if !s.my_class_cn.is_empty() {
        format!("{}套牌", s.my_class_cn)
    } else {
        "未命名套牌".to_string()
    };

    // 右内侧复制/导入小按钮
    let show_import = left && !s.opponent.specified && !draft;
    let show_copy = (!left && (!s.my_deck_code.is_empty() || !s.my_deck_remaining.is_empty() || !s.my_played_cards.is_empty()))
        || (left && !s.opp_played_cards.is_empty());
    let mut text_right = name_w - 4.0;
    if show_copy {
        let bx = text_right - 18.0;
        let by = y + 5.0;
        if pt_in(cur, bx, by, 18.0, 20.0) {
            fill_rect(rt, bx, by, 18.0, 20.0, c4());
        }
        draw_copy_icon(rt, bx + 9.0, by + 10.0, tiles.panel.is_copied_active(), c1());
        tiles.panel.push_btn(bx, by, 18.0, 20.0, BtnKind::CopyDeck);
        text_right = bx - 2.0;
    }
    if show_import {
        let bx = text_right - 18.0;
        let by = y + 5.0;
        if pt_in(cur, bx, by, 18.0, 20.0) {
            fill_rect(rt, bx, by, 18.0, 20.0, c4());
        }
        draw_import_icon(rt, bx + 9.0, by + 10.0, c1());
        tiles.panel.push_btn(bx, by, 18.0, 20.0, BtnKind::ImportDeck);
        text_right = bx - 2.0;
    }
    let avail = (text_right - 6.0).max(16.0);
    let label = shorten(&raw_name, ((avail / 12.2).floor() as usize).max(2));
    draw_text(rt, &res.font_title_fs, &label, 6.0, y, avail, TITLE_H, c1());

    // 右侧：两个紧贴的 60×30 方块（手牌 / 牌库），支持悬停提示
    let hand_cnt = if draft {
        0
    } else if left {
        s.opp_hand.len() as i32
    } else {
        s.my_hand.len() as i32
    };
    let deck_cnt = if left { s.opp_deck_count } else { s.my_deck_count };
    let side = if left { "left" } else { "right" };

    for (idx, count) in [hand_cnt, deck_cnt].into_iter().enumerate() {
        let rx = name_w + idx as f32 * item_w;
        fill_rect(rt, rx, y, item_w, TITLE_H, c5());
        let icon_w = (item_w - 28.0).max(18.0);
        let icx = rx + icon_w * 0.5 + 1.0;
        let icy = y + TITLE_H * 0.5;
        if idx == 0 {
            draw_hand_icon(rt, icx, icy, c1());
        } else {
            draw_deck_icon(rt, icx, icy, c1());
        }
        let bx = rx + item_w - 27.0;
        let by = y + 3.0;
        fill_rect(rt, bx, by, 24.0, 24.0, c7());
        draw_text(
            rt,
            &res.font_badge_num,
            &count.to_string(),
            bx,
            by - 0.5,
            24.0,
            24.0,
            c1(),
        );
        tiles.hits.push(CardHit {
            id: format!("recap:{side}:{}", if idx == 0 { "hand" } else { "deck" }),
            rect: D2D_RECT_F {
                left: rx,
                top: y,
                right: rx + item_w,
                bottom: y + TITLE_H,
            },
        });
    }
    // 锐利单像素边框与分割线（无 2px 重叠）
    stroke_rect(rt, 0.0, y, w, TITLE_H, 1.0, c1());
    draw_line(rt, (name_w + 0.5, y), (name_w + 0.5, y + TITLE_H), 1.0, c1());
    draw_line(rt, (name_w + item_w + 0.5, y), (name_w + item_w + 0.5, y + TITLE_H), 1.0, c1());

    y + TITLE_H
}

/// 标题栏下方 Firestone 风格胜率概览条（总胜率 + 当前对阵胜率，高 24 DIP）
fn draw_winrate_recap(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    s: &GameSnapshot,
    left: bool,
    w: f32,
    y: f32,
) -> f32 {
    let (sd, sm) = winrate_visible(s, left);
    if !sd && !sm {
        return y;
    }
    let mut cells: Vec<(String, u32, u32)> = Vec::with_capacity(2);
    if sd {
        cells.push(("总计".to_string(), s.deck_wr.0, s.deck_wr.1));
    }
    if sm {
        let opp = if s.opp_class_cn.is_empty() {
            "对阵".to_string()
        } else {
            format!("对{}", shorten(&s.opp_class_cn, 3))
        };
        cells.push((opp, s.matchup_wr.0, s.matchup_wr.1));
    }
    let cw = w / cells.len() as f32;
    fill_rect(rt, 0.0, y, w, WINRATE_H, c6());
    for (i, (label, win, loss)) in cells.iter().enumerate() {
        let x = i as f32 * cw;
        let tot = (*win + *loss).max(1);
        let pct = (*win as f32 * 100.0 / tot as f32).round() as u32;
        let pct_col = if pct >= 50 {
            rgb(WIN_GREEN, 1.0)
        } else {
            rgba(0xff, 0x6b, 0x6b, 1.0)
        };
        let txt = format!("{label} {pct}%  {win}-{loss}");
        draw_text(rt, &res.font_tiny_center, &txt, x + 2.0, y, cw - 4.0, WINRATE_H, pct_col);
        if i > 0 {
            draw_line(rt, (x + 0.5, y), (x + 0.5, y + WINRATE_H), 1.0, c3());
        }
    }
    stroke_rect(rt, 0.0, y, w, WINRATE_H, 1.0, c3());
    y + WINRATE_H
}

/// 死亡骑士符文栏（dk-runes.component.scss）
fn draw_dk_runes(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    tiles: &mut TileRenderer<'_>,
    s: &GameSnapshot,
    left: bool,
    w: f32,
    y: f32,
) -> f32 {
    let label = rune_label(s, left);
    fill_rect(rt, 0.0, y, w, RUNES_H, c7());
    let chars: Vec<char> = label.chars().take(3).collect();
    let total_w = 34.0 + chars.len() as f32 * 28.0;
    let sx = ((w - total_w) * 0.5).max(8.0);
    draw_text(rt, &res.font_title_fs, "符文", sx, y, 32.0, RUNES_H, c1());
    for (i, ch) in chars.into_iter().enumerate() {
        let cx = sx + 36.0 + i as f32 * 28.0 + 11.0;
        let cy = y + RUNES_H * 0.5;
        let (fill, ring, txt) = match ch {
            '血' => (rgba(0x7c, 0x16, 0x20, 1.0), rgba(0xff, 0x5c, 0x6c, 1.0), "血"),
            '冰' => (rgba(0x16, 0x4b, 0x80, 1.0), rgba(0x63, 0xc5, 0xff, 1.0), "冰"),
            '邪' => (rgba(0x1a, 0x5e, 0x34, 1.0), rgba(0x61, 0xe8, 0x8c, 1.0), "邪"),
            _ => (c4(), c3(), "?"),
        };
        fill_circle(rt, cx, cy, 10.5, fill);
        stroke_circle(rt, cx, cy, 10.5, 1.5, ring);
        draw_text(rt, &res.font_tiny_center, txt, cx - 10.0, cy - 10.0, 20.0, 20.0, rgb(CARD_NAME_HEX, 1.0));
    }
    let side = if left { "left" } else { "right" };
    tiles.hits.push(CardHit {
        id: format!("counter:{side}:12"),
        rect: D2D_RECT_F {
            left: 0.0,
            top: y,
            right: w,
            bottom: y + RUNES_H,
        },
    });
    y + RUNES_H
}

/// 竞技场法力曲线（Firestone 深蓝冰蓝版）
fn draw_curve(rt: &ID2D1RenderTarget, res: &D2dResources, s: &GameSnapshot, w: f32, y: f32) {
    fill_rect(rt, 0.0, y, w, 58.0, c7());
    let step = (w - 12.0) / 8.0;
    let max = (*s.my_deck_curve.iter().max().unwrap_or(&1)).max(1) as f32;
    for (i, &n) in s.my_deck_curve.iter().enumerate() {
        let x = 6.0 + i as f32 * step;
        let bh = (n as f32 / max) * 22.0;
        let col = if n > 0 { rgba(0x35, 0x7e, 0xe3, 1.0) } else { c4() };
        fill_rect(rt, x + 3.0, y + 38.0 - bh, (step - 6.0).max(4.0), bh.max(1.0), col);
        if n > 0 {
            draw_text(rt, &res.font_tiny_center, &n.to_string(), x, y + 21.0 - bh, step, 16.0, c1());
        }
        let lbl = ["0", "1", "2", "3", "4", "5", "6", "7+"][i];
        draw_text(rt, &res.font_tiny_center, lbl, x, y + 39.0, step, 17.0, c2());
    }
}

/// 竞技场选择英雄列表（Firestone 主题）
fn draw_hero_table(rt: &ID2D1RenderTarget, res: &D2dResources, panel: &mut Panel, s: &GameSnapshot, w: f32, h: f32) {
    use crate::ai::picks::heroes::HeroRow;
    let rows = &s.arena_draft.hero_rows;
    let mut y = draw_control_bar(rt, res, panel, w);
    fill_rect(rt, 0.0, y, w, TITLE_H, c7());
    stroke_rect(rt, 0.0, y, w, TITLE_H, 1.0, c1());
    let count = rows.iter().filter(|r| r.slot.is_some()).count();
    let note = if rows.iter().all(|r| r.estimated_pick.is_none()) {
        "暂无样本".to_string()
    } else if rows.iter().any(|r| r.recommended) {
        "★ 推荐最高".to_string()
    } else {
        format!("{count} / 3 职业")
    };
    draw_text(rt, &res.font_title_fs, "选择英雄", 8.0, y, 86.0, TITLE_H, c1());
    draw_text(rt, &res.font_right_fs, &note, 86.0, y, w - 94.0, TITLE_H, gold());
    y += TITLE_H;

    let col = (w * 0.25).max(46.0);
    let x = w - 2.0 * col - 6.0;
    fill_rect(rt, 0.0, y, w, SUB_H, c7());
    draw_text(rt, &res.font_tiny_center, "职业", 18.0, y, (x - 18.0).max(30.0), SUB_H, c2());
    draw_text(rt, &res.font_right_fs, "选取率", x, y, col, SUB_H, gold());
    draw_text(rt, &res.font_right_fs, "胜率", x + col, y, col, SUB_H, c1());
    y += SUB_H;

    let step = ((h - y) / rows.len().max(1) as f32).clamp(22.0, CARD_STEP);
    for r in rows {
        if y + 10.0 > h {
            break;
        }
        let bg = if r.recommended {
            c5()
        } else if r.slot.is_some() {
            c4()
        } else {
            c6()
        };
        fill_rect(rt, 0.0, y, w, step - 2.0, bg);
        if r.recommended {
            stroke_rect(rt, 0.0, y, w, step - 2.0, 1.0, gold());
        }
        if let Some(slot) = r.slot {
            draw_text(rt, &res.font_tiny_center, ["左", "中", "右"][slot], 2.0, y, 18.0, step - 2.0, gold());
        }
        let name = format!("{}{}", r.name, if r.recommended { " ★" } else { "" });
        draw_text(rt, &res.font_card_fs, &shorten(&name, 7), 22.0, y, (x - 22.0).max(30.0), step - 2.0, rgb(CARD_NAME_HEX, 1.0));
        draw_text(rt, &res.font_right_fs, &HeroRow::rate(r.estimated_pick), x, y, col, step - 2.0, gold());
        draw_text(rt, &res.font_right_fs, &HeroRow::rate(r.win_rate), x + col, y, col, step - 2.0, c1());
        y += step;
    }
}

pub(super) fn render(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    tiles: &mut TileRenderer<'_>,
    s: &GameSnapshot,
    w: f32,
    h: f32,
    left: bool,
) -> Result<(), windows::core::Error> {
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&c7()));
    }

    // 最小化圆形悬浮徽标模式
    if tiles.panel.minimized {
        let count = if left { s.opp_deck_count } else { s.my_deck_count };
        let hovered = tiles.panel.cursor.is_some();
        draw_minimized_widget(rt, res, w, h, left, count, hovered);
        tiles.panel.push_btn(0.0, 0.0, w, h, BtnKind::Restore);
        return unsafe { rt.EndDraw(None, None) };
    }

    let draft = s.mode == GameMode::ArenaDraft;
    if draft && !left && !s.arena_draft.hero_rows.is_empty() {
        draw_hero_table(rt, res, tiles.panel, s, w, h);
        return unsafe { rt.EndDraw(None, None) };
    }

    let opt = &s.table.options;
    let mut y = 0.0;
    if opt.show_control_bar || draft {
        y = draw_control_bar(rt, res, tiles.panel, w);
    }
    if opt.show_title_bar || draft {
        y = draw_title_bar(rt, res, tiles, s, left, w, y);
    }
    y = draw_winrate_recap(rt, res, s, left, w, y);
    if !draft && s.in_match() && opt.show_dk_runes && opt.mechanics && !rune_label(s, left).is_empty() {
        y = draw_dk_runes(rt, res, tiles, s, left, w, y);
    }
    if !draft {
        y = table::mana_bar(rt, res, s, left, w, y);
    }

    let list_top = y;
    let list_h = (h - list_top).max(0.0);
    let items = build_items(tiles.panel, s, left);
    let content_h: f32 = items.iter().map(ListItem::height).sum();
    let max_scroll = (content_h - list_h).max(0.0);
    tiles.panel.list_top = list_top;
    tiles.panel.list_bottom = h;
    tiles.panel.max_scroll = max_scroll;
    tiles.panel.scroll_y = tiles.panel.scroll_y.clamp(0.0, max_scroll);
    let scroll_y = tiles.panel.scroll_y;
    let cur = tiles.panel.cursor;
    let color_mana = opt.color_mana_cost;

    let clip = D2D_RECT_F {
        left: 0.0,
        top: list_top,
        right: w,
        bottom: h,
    };
    unsafe {
        rt.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
    }

    let mut cy = list_top - scroll_y;
    for item in items {
        let ih = item.height();
        let bottom = cy + ih;
        if bottom > list_top && cy < h {
            match item {
                ListItem::Zone { slot, title, count, folded } => {
                    let hovered = cur.is_some_and(|(px, py)| {
                        px >= 0.0 && px < w && py >= cy.max(list_top) && py < bottom.min(h)
                    });
                    fill_rect(rt, 0.0, cy, w, ZONE_H, if hovered { rgba(0x10, 0x13, 0x2c, 1.0) } else { c7() });
                    let heading = format!("{title} ({count})");
                    draw_text(rt, &res.font_zone, &heading, 12.0, cy, w - 24.0, ZONE_H, c1());
                    // 右侧折叠箭头 collapse-caret（12×6）
                    let ax = w - 14.0;
                    let ay = cy + ZONE_H * 0.5;
                    if folded {
                        draw_line(rt, (ax - 5.0, ay + 2.5), (ax, ay - 2.5), 1.5, c1());
                        draw_line(rt, (ax, ay - 2.5), (ax + 5.0, ay + 2.5), 1.5, c1());
                    } else {
                        draw_line(rt, (ax - 5.0, ay - 2.5), (ax, ay + 2.5), 1.5, c1());
                        draw_line(rt, (ax, ay + 2.5), (ax + 5.0, ay - 2.5), 1.5, c1());
                    }
                    tiles.panel.push_btn(
                        0.0,
                        cy.max(list_top),
                        w,
                        (bottom.min(h) - cy.max(list_top)).max(0.0),
                        BtnKind::ToggleZone(slot),
                    );
                }
                ListItem::Sub(title) => {
                    fill_rect(rt, 0.0, cy, w, SUB_H, c7());
                    draw_text(rt, &res.font_zone_left, title, 10.0, cy, w - 16.0, SUB_H, c1());
                }
                ListItem::Card {
                    card,
                    badges,
                    hover_id,
                    dim,
                    highlight,
                    show_prob,
                    right_tag,
                } => {
                    let vis_top = cy.max(list_top);
                    let vis_bot = (cy + CARD_H).min(h);
                    let hovered = cur.is_some_and(|(px, py)| {
                        px >= 0.0 && px < w && py >= vis_top && py < vis_bot
                    });
                    let cost_delta = if opt.show_updated_cost && card.base_cost >= 0 && card.cost >= 0 {
                        (card.cost - card.base_cost).signum() as i8
                    } else {
                        0
                    };
                    draw_firestone_card(
                        rt,
                        res,
                        tiles,
                        0.0,
                        cy,
                        w,
                        CARD_H,
                        &card,
                        CardDrawOpts {
                            color_mana_cost: color_mana,
                            badges,
                            dim,
                            highlight,
                            hovered,
                            show_prob,
                            cost_delta,
                            show_stats_change: opt.show_stats_change,
                            class_accent: None,
                            right_tag: right_tag.as_deref(),
                        },
                    );
                    if vis_bot > vis_top && !hover_id.is_empty() {
                        tiles.hits.push(CardHit {
                            id: hover_id,
                            rect: D2D_RECT_F {
                                left: 0.0,
                                top: vis_top,
                                right: w,
                                bottom: vis_bot,
                            },
                        });
                    }
                    // 变形缩进子行（30 DIP 缩进 + L 形连接线）
                    if let Some(ref sub) = card.sub_card {
                        let sy = cy + CARD_STEP;
                        let sv_top = sy.max(list_top);
                        let sv_bot = (sy + SUB_CARD_H).min(h);
                        if sv_bot > sv_top {
                            fill_rect(rt, 0.0, sy, SUB_INDENT, SUB_CARD_H, c7());
                            draw_line(rt, (15.0, sy - 2.0), (15.0, sy + SUB_CARD_H * 0.5), 1.3, c2());
                            draw_line(
                                rt,
                                (15.0, sy + SUB_CARD_H * 0.5),
                                (SUB_INDENT - 3.0, sy + SUB_CARD_H * 0.5),
                                1.3,
                                c2(),
                            );
                            let sub_hov = cur.is_some_and(|(px, py)| {
                                px >= SUB_INDENT && px < w && py >= sv_top && py < sv_bot
                            });
                            draw_firestone_card(
                                rt,
                                res,
                                tiles,
                                SUB_INDENT,
                                sy,
                                (w - SUB_INDENT).max(60.0),
                                SUB_CARD_H,
                                sub,
                                CardDrawOpts {
                                    color_mana_cost: color_mana,
                                    badges: CardBadges::default(),
                                    dim: DimKind::Used,
                                    hovered: sub_hov,
                                    ..Default::default()
                                },
                            );
                            if !sub.card_id.is_empty() {
                                tiles.hits.push(CardHit {
                                    id: sub.card_id.clone(),
                                    rect: D2D_RECT_F {
                                        left: SUB_INDENT,
                                        top: sv_top,
                                        right: w,
                                        bottom: sv_bot,
                                    },
                                });
                            }
                        }
                    }
                }
                ListItem::Note(text) => {
                    fill_rect(rt, 0.0, cy, w, ih, c7());
                    draw_text(rt, &res.font_small, &text, 10.0, cy, w - 20.0, ih, c2());
                }
                ListItem::Curve => {
                    draw_curve(rt, res, s, w, cy);
                }
            }
        }
        cy = bottom;
    }

    // 极细 Firestone 滚动条（悬停变亮 #9fb6d7，常驻淡显 #5a5f87）
    if max_scroll > 0.5 && list_h > 20.0 {
        let thumb_h = ((list_h * list_h) / content_h).clamp(24.0, 100.0_f32.min(list_h));
        let thumb_y = list_top + (list_h - thumb_h) * (scroll_y / max_scroll);
        let col = if cur.is_some() { c1() } else { rgb(C3, 0.72) };
        fill_rect(rt, w - 4.0, thumb_y, 3.0, thumb_h, col);
    }

    unsafe {
        rt.PopAxisAlignedClip();
        rt.EndDraw(None, None)
    }
}

#[cfg(test)]
mod tests;
