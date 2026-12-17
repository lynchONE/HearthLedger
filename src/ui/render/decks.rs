//! 两侧共用版式。标题与牌行共用同一套逻辑坐标，折叠、滚动后同步更新悬停区域。
use super::*;
mod stats;
mod table;
pub use stats::counter_detail;
const HEAD: f32 = 44.;
const BAR: f32 = 28.;
const STEP: f32 = 27.;
const MIN_STEP: f32 = 20.;
const PAD: f32 = 5.;
const ORDER_STEP: f32 = 25.;

pub struct Panel {
    pub impact: Option<std::rc::Rc<crate::carddb::impact::Impact>>,
    folded: [bool; 8],
    start: [usize; 8],
    regions: Vec<Region>,
    context: Option<(GameMode, bool)>,
}
impl Default for Panel {
    fn default() -> Self {
        let mut folded = [false; 8];
        folded[7] = true;
        Self {
            impact: None,
            folded,
            start: [0; 8],
            regions: vec![],
            context: None,
        }
    }
}
struct Region {
    slot: usize,
    top: f32,
    bottom: f32,
    limit: usize,
}

impl Panel {
    fn order_rows(&self, s: &GameSnapshot) -> usize {
        if self.folded[3] {
            0
        } else {
            s.deck_order.len().min(5)
        }
    }
    pub fn begin_draw(&mut self) {
        self.regions.clear();
    }
    pub fn prepare(&mut self, s: &GameSnapshot) {
        let key = (s.mode, s.is_demo);
        if self.context != Some(key) {
            *self = Self {
                context: Some(key),
                ..Default::default()
            };
        }
    }
    pub fn interact(&mut self, y: f32, delta: i32) -> bool {
        let Some(r) = self.regions.iter().find(|r| y >= r.top && y < r.bottom) else {
            return false;
        };
        let i = r.slot;
        if delta == 0 {
            if y >= r.top + BAR {
                return false;
            }
            self.folded[i] = !self.folded[i];
            self.start[i] = 0;
        } else {
            if r.limit == 0 {
                return false;
            }
            self.start[i] = self.start[i]
                .saturating_add_signed(if delta > 0 { -3 } else { 3 })
                .min(r.limit);
        }
        true
    }
    fn rows(&self, s: &GameSnapshot, left: bool) -> [usize; 7] {
        let len = if left {
            [s.opponent.forecast.rows.len(), 0, s.opp_played_cards.len().max(1)]
        } else if s.mode == GameMode::ArenaDraft {
            [s.my_deck_remaining.len().max(1), 0, 0]
        } else {
            [
                (s.my_deck_remaining.len()
                    + s.spent_rows().len()
                    + usize::from(s.unidentified_deck_count() > 0))
                .max(1),
                s.my_hand.len().max(1),
                s.my_played_cards.len().max(1),
            ]
        };
        let r = s.inserts(left);
        std::array::from_fn(|i| {
            if self.folded[section_slot(left, i)] {
                0
            } else if i == 6 {
                s.graveyard(left).len()
            } else if i == 5 {
                s.field(left).len()
            } else if i == 3 {
                r.active.len()
            } else if i == 4 {
                r.history.len()
            } else {
                len[i]
            }
        })
    }
    fn fixed(&self, s: &GameSnapshot, left: bool) -> f32 {
        let r = s.inserts(left);
        HEAD + PAD
            + stats::height(s, left)
            + if s.graveyard(left).is_empty() { 0. } else { BAR }
            + table::height(s)
            + if s.field(left).is_empty() { 0. } else { BAR }
            + if r.active.is_empty() { 0. } else { BAR }
            + if r.history.is_empty() { 0. } else { BAR }
            + if left {
                BAR * 2.
                    + if s.opponent.forecast.title.is_empty() {
                        0.
                    } else {
                        BAR + if self.folded[3] { 0. } else { 20. }
                    }
                    + if self.folded[0] { 0. } else { 48. }
                    + if s.opp_secrets.is_empty() {
                        0.
                    } else {
                        BAR + if self.folded[1] {
                            0.
                        } else {
                            22. * s.opp_secrets.len() as f32
                        }
                    }
            } else if s.mode == GameMode::ArenaDraft {
                BAR + if s.my_deck_remaining.is_empty() || self.folded[0] {
                    0.
                } else {
                    56.
                }
            } else {
                BAR * 3.
                    + if s.deck_order.is_empty() {
                        0.
                    } else {
                        BAR + ORDER_STEP * self.order_rows(s) as f32
                    }
            }
    }
    pub fn ideal_height(&self, s: &GameSnapshot, left: bool) -> f32 {
        if !left && s.mode == GameMode::ArenaDraft && !s.arena_draft.hero_rows.is_empty() {
            return HEAD + BAR + STEP * s.arena_draft.hero_rows.len() as f32 + PAD;
        }
        let rows = self.capped(s, left);
        self.fixed(s, left) + STEP * rows.iter().sum::<usize>() as f32
    }
    fn capped(&self, s: &GameSnapshot, left: bool) -> [usize; 7] {
        let mut rows = self.rows(s, left);
        if left {
            rows[0] = rows[0].min(6);
        }
        rows[3] = rows[3].min(5);
        rows[4] = rows[4].min(3);
        rows[5] = rows[5].min(4);
        rows[6] = rows[6].min(4);
        rows
    }
    // 牌序和奥秘也可滚动，先为每个展开的列表留一行。
    fn layout(&self, s: &GameSnapshot, left: bool, h: f32) -> ([usize; 7], f32, usize, bool) {
        let rows = self.capped(s, left);
        let reserve = rows.iter().filter(|&&n| n > 0).count() as f32 * MIN_STEP;
        let (aux, pitch) = if left {
            (if self.folded[1] { 0 } else { s.opp_secrets.len() }, 22.)
        } else if s.mode == GameMode::ArenaDraft {
            (0, ORDER_STEP)
        } else {
            (self.order_rows(s), ORDER_STEP)
        };
        let mut free = h - self.fixed(s, left);
        // 先保证各列表能读到一行，极矮窗口暂时让出计时和水晶所在行。
        let compact = free + (aux.saturating_sub(1) as f32) * pitch < reserve;
        if compact {
            free += table::height(s);
        }
        let shrink = (((reserve - free) / pitch).ceil() as usize).min(aux.saturating_sub(1));
        let avail = (free + shrink as f32 * pitch).max(1.);
        let mut visible = rows;
        let max = ((avail / MIN_STEP) as usize).max(rows.iter().filter(|&&n| n > 0).count());
        while visible.iter().sum::<usize>() > max {
            let idx = (0..visible.len()).max_by_key(|&i| visible[i]).unwrap();
            visible[idx] -= 1;
        }
        let step = (avail / visible.iter().sum::<usize>().max(1) as f32).min(STEP);
        (visible, step, aux - shrink, compact)
    }
}

fn section_slot(left: bool, i: usize) -> usize {
    match i {
        0 if left => 3,
        3..=6 => i + 1,
        _ => i,
    }
}

fn cream() -> D2D1_COLOR_F {
    rgba(255, 239, 205, 1.)
}
fn gold() -> D2D1_COLOR_F {
    rgba(244, 197, 119, 1.)
}
fn muted() -> D2D1_COLOR_F {
    rgba(190, 181, 188, 1.)
}
fn line(rt: &ID2D1RenderTarget, a: (f32, f32), b: (f32, f32), width: f32, c: D2D1_COLOR_F) {
    if let Some(color) = brush(rt, c) {
        unsafe {
            rt.DrawLine(
                D2D_POINT_2F { x: a.0, y: a.1 },
                D2D_POINT_2F { x: b.0, y: b.1 },
                &color,
                width,
                None,
            );
        }
    }
}
fn emblem(rt: &ID2D1RenderTarget, x: f32, y: f32, left: bool, cls: &str) {
    let (tint, _) = class_banner_colors(cls);
    fill_round_rect(rt, x - 15., y - 15., 30., 30., 15., rgba(15, 12, 21, 1.));
    fill_round_rect(rt, x - 13., y - 13., 26., 26., 13., tint);
    stroke_round_rect(rt, x - 14., y - 14., 28., 28., 14., 1.1, gold());
    if left {
        for sign in [-1., 1.] {
            for a in [-1., 1.] {
                line(rt, (x + a * 9., y), (x + a * 3., y + sign * 5.), 1.3, cream());
            }
            line(rt, (x - 3., y + sign * 5.), (x + 3., y + sign * 5.), 1.3, cream());
        }
        fill_round_rect(rt, x - 3., y - 3., 6., 6., 3., gold());
    } else {
        stroke_round_rect(rt, x - 6., y - 7.5, 10., 13., 1.6, 1.3, cream());
        line(rt, (x - 3., y + 8.), (x + 7., y + 8.), 1.4, gold());
        line(rt, (x + 7., y + 8.), (x + 7., y - 5.), 1.4, gold());
        fill_round_rect(rt, x - 3., y - 3., 4., 4., 2., gold());
    }
}
pub(super) fn shorten(s: &str, limit: usize) -> std::borrow::Cow<'_, str> {
    if s.chars().count() <= limit {
        s.into()
    } else {
        format!("{}…", s.chars().take(limit.saturating_sub(1)).collect::<String>()).into()
    }
}
fn header(rt: &ID2D1RenderTarget, res: &D2dResources, s: &GameSnapshot, w: f32, left: bool) {
    let draft = s.mode == GameMode::ArenaDraft;
    let (cls, name) = if left {
        (&s.opp_class, &s.opp_class_cn)
    } else if draft {
        (&s.arena_draft.hero_class, &s.arena_draft.hero_name)
    } else {
        (&s.my_class, &s.my_class_cn)
    };
    let side = if left {
        "对手"
    } else if draft {
        "竞技场"
    } else {
        "我方"
    };
    let title = if cls.is_empty() || name.is_empty() || name == "未知职业" {
        format!("{side}套牌")
    } else {
        format!("{side}  ·  {name}")
    };
    let color = if left {
        rgba(92, 34, 51, 1.)
    } else {
        rgba(57, 40, 63, 1.)
    };
    fill_grad_round_rect(rt, 0., 0., w, HEAD, 0., color, rgba(29, 24, 36, 1.), true);
    let accent = if left { rgba(242, 117, 122, 1.) } else { gold() };
    fill_grad_round_rect(rt, 0., 0., w, 2., 0., accent, rgba(201, 127, 66, 0.05), true);
    emblem(rt, 22., 22., left, cls);
    let tail = if draft {
        if s.arena_draft.counts_pending() {
            format!("{} 种", s.my_deck_remaining.len())
        } else {
            format!("{} / 30", s.my_deck_count)
        }
    } else if left {
        format!("牌库  {}", s.opp_deck_count)
    } else {
        format!("第 {} 回合", s.display_turn())
    };
    let subtitle = if draft {
        ""
    } else if left {
        &s.opp_name
    } else {
        &s.my_deck_name
    };
    let sub = !subtitle.is_empty() && subtitle != side && subtitle != title;
    let space = w - 136.;
    draw_text_shadow(
        rt,
        if title.chars().count() as f32 * 15. > space {
            &res.font_card
        } else {
            &res.font_title
        },
        &title,
        44.,
        1.,
        space,
        if sub { 25. } else { HEAD },
        cream(),
    );
    if sub {
        draw_text(
            rt,
            &res.font_small,
            &shorten(subtitle, (space / 12.) as usize),
            44.,
            23.,
            space,
            18.,
            muted(),
        );
    }
    draw_text(rt, &res.font_right, &tail, w - 113., 1., 74., HEAD, accent);
    for sign in [-1., 1.] {
        line(
            rt,
            (w - 26., 22. - sign * 4.),
            (w - 18., 22. + sign * 4.),
            1.55,
            muted(),
        );
    }
    fill_round_rect(rt, 0., HEAD - 1., w, 1., 0., rgba(211, 156, 126, 0.26));
}
fn bar(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    panel: &mut Panel,
    slot: usize,
    top: f32,
    w: f32,
    title: &str,
    n: i32,
    hint: &str,
    accent: D2D1_COLOR_F,
    body: f32,
    limit: usize,
) {
    let folded = panel.folded[slot];
    panel.regions.push(Region {
        slot,
        top,
        bottom: top + BAR + body,
        limit,
    });
    let y = top + BAR / 2.;
    fill_grad_round_rect(
        rt,
        0.,
        top,
        w,
        BAR - 1.,
        0.,
        rgba(55, 43, 56, 1.),
        rgba(36, 31, 43, 1.),
        true,
    );
    let (a, b, c) = if folded {
        ((11., y - 4.), (15., y), (11., y + 4.))
    } else {
        ((9., y - 2.), (13., y + 2.), (17., y - 2.))
    };
    line(rt, a, b, 1.6, accent);
    line(rt, b, c, 1.6, accent);
    draw_text(
        rt,
        &res.font_card,
        &format!("{title}   {n}"),
        24.,
        top,
        w - 110.,
        BAR,
        accent,
    );
    draw_text(
        rt,
        &res.font_right,
        if folded { "展开" } else { hint },
        w - 98.,
        top,
        88.,
        BAR,
        muted(),
    );
}
fn curve(rt: &ID2D1RenderTarget, res: &D2dResources, s: &GameSnapshot, w: f32, y: f32) {
    let step = (w - 14.) / 8.;
    let max = (*s.my_deck_curve.iter().max().unwrap()).max(1) as f32;
    for (i, &n) in s.my_deck_curve.iter().enumerate() {
        let x = 7. + i as f32 * step;
        let h = n as f32 / max * 19.;
        let active = rgba(137, 205, 255, 1.);
        fill_grad_round_rect(
            rt,
            x + 4.,
            y + 35. - h,
            step - 8.,
            h.max(1.),
            1.5,
            if n > 0 { active } else { rgba(80, 71, 87, 1.) },
            rgba(56, 102, 201, 1.),
            false,
        );
        if n > 0 {
            draw_text(
                rt,
                &res.font_center_bold,
                &n.to_string(),
                x,
                y + 18. - h,
                step,
                17.,
                cream(),
            );
        }
        draw_text(
            rt,
            &res.font_center_bold,
            if i == 7 {
                "7+"
            } else {
                ["0", "1", "2", "3", "4", "5", "6"][i]
            },
            x,
            y + 35.,
            step,
            19.,
            muted(),
        );
    }
}
pub(super) fn clue_color(c: &crate::gamestate::OpponentHandCard) -> D2D1_COLOR_F {
    if !c.known_id.is_empty() {
        rgba(126, 236, 193, 1.)
    } else if c.is_coin || !c.clue.rule.is_empty() || c.clue.forged {
        gold()
    } else if c.is_created {
        rgba(224, 165, 255, 1.)
    } else {
        rgba(158, 198, 250, 1.)
    }
}
fn hand(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    tiles: &mut TileRenderer<'_>,
    s: &GameSnapshot,
    w: f32,
    y: f32,
) {
    let count = s.opp_hand.len().max(10);
    let pitch = (w - 12.) / count as f32;
    for i in 0..count {
        let x = 6. + pitch * i as f32 + 1.;
        let cw = pitch - 2.;
        let Some(c) = s.opp_hand.get(i) else {
            stroke_round_rect(
                rt,
                x + 1.,
                y + 6.,
                cw - 2.,
                34.,
                3.,
                0.8,
                rgba(139, 119, 153, 0.28),
            );
            continue;
        };
        let col = clue_color(c);
        let bg = if c.is_created {
            rgba(99, 62, 126, 1.)
        } else if c.is_coin {
            rgba(122, 84, 36, 1.)
        } else {
            rgba(56, 79, 116, 1.)
        };
        fill_grad_round_rect(rt, x, y + 5., cw, 36., 3., bg, rgba(30, 24, 40, 1.), false);
        stroke_round_rect(rt, x + 0.5, y + 5.5, cw - 1., 35., 3., 1., col);
        draw_text_shadow(rt, &res.font_center_bold, &c.age(), x, y + 5., cw, 18., cream());
        draw_text(rt, &res.font_center_bold, c.symbol(), x, y + 22., cw, 18., col);
        tiles.hits.push(CardHit {
            id: c.hover_id(),
            rect: D2D_RECT_F {
                left: x,
                top: y + 5.,
                right: x + cw,
                bottom: y + 41.,
            },
        });
    }
}

pub(super) fn row(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    tiles: &mut TileRenderer<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    card: &DeckCardView,
    prob: bool,
) {
    tiles.hits.push(CardHit {
        id: card.card_id.clone(),
        rect: D2D_RECT_F {
            left: x,
            right: x + w,
            top: y,
            bottom: y + h,
        },
    });
    let rarity = rarity_color(&card.rarity);
    let ink = rgba(31, 27, 38, 1.);
    let prob_w = if prob { 41. } else { 0. };
    let end = x + w - prob_w;
    let art_w = (h * 4.7).min(w * 0.56);
    let art_x = end - art_w;
    fill_round_rect(rt, x, y, w, h, 0., ink);
    if let Some(bmp) = get_card_tile_bitmap(rt, tiles, &card.card_id) {
        let size = unsafe { bmp.GetSize() };
        let ratio = (art_w / size.width).max(h / size.height);
        let dx = ((size.width - art_w / ratio) * 0.5).max(0.);
        let dy = ((size.height - h / ratio) * 0.5).max(0.);
        let src = D2D_RECT_F {
            left: dx,
            right: size.width - dx,
            top: dy,
            bottom: size.height - dy,
        };
        let dst = D2D_RECT_F {
            left: art_x,
            top: y,
            right: end,
            bottom: y + h,
        };
        unsafe {
            rt.DrawBitmap(
                bmp,
                Some(&dst),
                1.,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                Some(&src),
            );
        }
        fill_grad_round_rect(
            rt,
            art_x - 1.,
            y,
            art_w * 0.60 + 1.,
            h,
            0.,
            ink,
            rgba(31, 27, 38, 0.04),
            true,
        );
    } else {
        fill_grad_round_rect(
            rt,
            art_x,
            y,
            art_w,
            h,
            0.,
            ink,
            D2D1_COLOR_F { a: 0.22, ..rarity },
            true,
        );
    }
    let mana = 29.;
    fill_grad_round_rect(
        rt,
        x,
        y,
        mana,
        h,
        0.,
        rgba(55, 123, 192, 1.),
        rgba(32, 61, 120, 1.),
        false,
    );
    fill_round_rect(rt, x, y, 2.5, h, 0., rarity);
    draw_text_shadow(
        rt,
        &res.font_center_bold,
        &if card.cost < 0 {
            "?".into()
        } else {
            card.cost.to_string()
        },
        x + 1.,
        y,
        mana,
        h,
        rgba(247, 252, 255, 1.),
    );
    let count = if prob { card.remaining } else { card.total };
    let badge = if card.created && count > 1 {
        format!("✦{count}")
    } else if card.created {
        "✦".into()
    } else if count == 0 {
        "?".into()
    } else if count > 1 {
        count.to_string()
    } else if card.rarity.eq_ignore_ascii_case("LEGENDARY") {
        "★".into()
    } else {
        String::new()
    };
    let reserved = if badge.is_empty() { 0. } else { 24. };
    if !badge.is_empty() {
        fill_grad_round_rect(
            rt,
            end - 31.,
            y,
            31.,
            h,
            0.,
            rgba(12, 8, 17, 0.),
            rgba(12, 8, 17, 0.98),
            true,
        );
        draw_text_shadow(
            rt,
            &res.font_center_bold,
            &badge,
            end - 23.,
            y,
            23.,
            h,
            if badge == "✦" {
                rgba(223, 168, 255, 1.)
            } else {
                gold()
            },
        );
    }
    if prob {
        draw_text(
            rt,
            &res.font_right,
            &if card.draw_prob_pct > 0. && card.draw_prob_pct < 1. {
                "<1%".into()
            } else if card.draw_prob_pct > 99. && card.draw_prob_pct < 100. {
                ">99%".into()
            } else {
                format!("{:.0}%", card.draw_prob_pct)
            },
            end,
            y,
            prob_w - 5.,
            h,
            if card.draw_prob_pct == 100. {
                rgba(129, 245, 193, 1.)
            } else if card.draw_prob_pct == 0. {
                rgba(154, 146, 156, 1.)
            } else {
                rgba(155, 201, 232, 1.)
            },
        );
    }
    let available = w - 37. - prob_w - reserved;
    let font = if card.name.chars().count() as f32 * 14. > available {
        &res.font_section
    } else {
        &res.font_card
    };
    draw_text_shadow(
        rt,
        font,
        &shorten(&card.name, (available / 12.5) as usize),
        x + 35.,
        y,
        available.max(24.),
        h,
        rgba(255, 249, 235, 1.),
    );
}

fn known_order(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    tiles: &mut TileRenderer<'_>,
    s: &GameSnapshot,
    w: f32,
    y: f32,
    visible: usize,
) -> f32 {
    let n = s.deck_order.len();
    let limit = n.saturating_sub(visible);
    let start = tiles.panel.start[3].min(limit);
    tiles.panel.start[3] = start;
    let hint = if limit > 0 {
        format!("{}–{} / {n} ↕", start + 1, start + visible)
    } else if s.deck_order.iter().filter(|p| p.label == "库底").count() > 1 {
        "库底顺序未知".into()
    } else {
        "已计入牌库".into()
    };
    bar(
        rt,
        res,
        tiles.panel,
        3,
        y,
        w,
        "已知牌序",
        n as i32,
        &hint,
        gold(),
        visible as f32 * ORDER_STEP,
        limit,
    );
    let mut y = y + BAR;
    for p in s.deck_order.iter().skip(start).take(visible) {
        let bottom = p.label == "库底";
        let (ink, accent) = if bottom {
            (rgba(55, 46, 78, 1.), rgba(219, 198, 255, 1.))
        } else {
            (rgba(20, 72, 63, 1.), rgba(151, 246, 211, 1.))
        };
        fill_round_rect(rt, PAD, y, 49., ORDER_STEP - 1., 2., ink);
        draw_text(
            rt,
            &res.font_center_bold,
            &p.label,
            PAD,
            y,
            49.,
            ORDER_STEP - 1.,
            accent,
        );
        if p.card.card_id.is_empty() {
            draw_text(
                rt,
                &res.font_small,
                "牌名未公开",
                PAD + 60.,
                y,
                w - 70.,
                ORDER_STEP,
                muted(),
            );
            y += ORDER_STEP;
            continue;
        }
        row(
            rt,
            res,
            tiles,
            PAD + 50.,
            y,
            w - PAD * 2. - 50.,
            ORDER_STEP - 1.,
            &p.card,
            false,
        );
        if let Some(hit) = tiles.hits.last_mut() {
            hit.id = format!("order:{}:{}", p.entity, p.card.card_id);
            hit.rect.left = PAD;
        }
        if tiles.panel.impact.as_ref().is_some_and(|imp| {
            imp.groups.iter().flat_map(|g| &g.hits).any(|t| {
                t.zone == crate::carddb::impact::Zone::Deck
                    && t.card_id == p.card.card_id
                    && (t.entity == 0 || t.entity == p.entity)
            })
        }) {
            stroke_round_rect(
                rt,
                PAD,
                y,
                w - 2. * PAD,
                ORDER_STEP - 1.,
                2.,
                1.5,
                rgba(88, 245, 192, 1.),
            );
        }
        y += ORDER_STEP;
    }
    y
}

fn hero_table(rt: &ID2D1RenderTarget, res: &D2dResources, s: &GameSnapshot, w: f32, h: f32) {
    use crate::ai::picks::heroes::HeroRow;
    let rows = &s.arena_draft.hero_rows;
    let mint = rgba(155, 224, 200, 1.);
    fill_grad_round_rect(
        rt,
        0.,
        0.,
        w,
        HEAD,
        0.,
        rgba(64, 40, 66, 1.),
        rgba(30, 25, 38, 1.),
        true,
    );
    fill_round_rect(rt, 0., 0., w, 2., 0., gold());
    draw_text(rt, &res.font_title, "选择英雄", 12., 0., 100., HEAD, cream());
    let count = rows.iter().filter(|r| r.slot.is_some()).count();
    let note = if rows.iter().all(|r| r.estimated_pick.is_none()) {
        "暂无完整选牌样本".into()
    } else if rows.iter().any(|r| r.recommended) {
        "★ 预估选取率最高".into()
    } else {
        format!("已识别 {count} / 3 个职业")
    };
    draw_text(rt, &res.font_right, &note, 105., 0., w - 116., HEAD, gold());
    let col = w * 0.27;
    let x = w - 2. * col - 10.;
    draw_text(rt, &res.font_small, "职业", 34., HEAD, x - 34., BAR, muted());
    draw_text(
        rt,
        &res.font_right,
        "预估选取率",
        x - 15.,
        HEAD,
        col + 15.,
        BAR,
        gold(),
    );
    draw_text(rt, &res.font_right, "胜率", x + col, HEAD, col, BAR, mint);
    let step = (h - HEAD - BAR - PAD) / rows.len() as f32;
    for (i, row) in rows.iter().enumerate() {
        let y = HEAD + BAR + i as f32 * step;
        let (tint, _) = class_banner_colors(row.class);
        let bg = if row.recommended {
            rgba(19, 79, 68, 1.)
        } else if row.slot.is_some() {
            rgba(66, 54, 60, 1.)
        } else {
            rgba(34, 30, 42, 1.)
        };
        fill_round_rect(rt, PAD, y, w - PAD * 2., step - 1., 2., bg);
        fill_round_rect(rt, PAD, y, 4., step - 1., 1., tint);
        if let Some(slot) = row.slot {
            draw_text(
                rt,
                &res.font_center_bold,
                ["左", "中", "右"][slot],
                10.,
                y,
                22.,
                step,
                gold(),
            );
        }
        let name = format!("{}{}", row.name, if row.recommended { " ★" } else { "" });
        draw_text(rt, &res.font_card, &name, 34., y, x - 12., step, cream());
        draw_text(
            rt,
            &res.font_right,
            &HeroRow::rate(row.estimated_pick),
            x,
            y,
            col,
            step,
            gold(),
        );
        draw_text(
            rt,
            &res.font_right,
            &HeroRow::rate(row.win_rate),
            x + col,
            y,
            col,
            step,
            mint,
        );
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
        rt.Clear(Some(&rgba(19, 16, 26, 1.)));
    }
    let draft = s.mode == GameMode::ArenaDraft;
    if draft && !left && !s.arena_draft.hero_rows.is_empty() {
        hero_table(rt, res, s, w, h);
        return unsafe { rt.EndDraw(None, None) };
    }
    header(rt, res, s, w, left);
    let (visible, step, aux, compact) = tiles.panel.layout(s, left, h);
    let rows = tiles.panel.rows(s, left);
    let mut y = HEAD;
    if !draft {
        stats::ribbon(rt, res, tiles, s, left, w, y);
        y += stats::height(s, left);
        if !compact {
            y = table::status(rt, res, s, left, w, y);
        }
        if !left && !s.deck_order.is_empty() {
            y = known_order(rt, res, tiles, s, w, y, aux);
        }
    }
    let mut hand_cards = vec![];
    if left {
        let mana = if s.table.options.mana && !compact {
            "从左到右".to_string()
        } else {
            format!("{} / {} 费", s.opp_mana, s.opp_max_mana)
        };
        let hp = if s.opp_hero_armor > 0 {
            format!("♥ {}+{}", s.opp_hero_hp, s.opp_hero_armor)
        } else {
            format!("♥ {}", s.opp_hero_hp)
        };
        let body = if tiles.panel.folded[0] { 0. } else { 48. };
        bar(
            rt,
            res,
            tiles.panel,
            0,
            y,
            w,
            "手牌",
            s.opp_hand.len() as i32,
            &mana,
            rgba(253, 168, 165, 1.),
            body,
            0,
        );
        if body > 0. {
            draw_text(
                rt,
                &res.font_right,
                &hp,
                (w - 159.).max(98.),
                y,
                (w - 181.).min(76.),
                BAR,
                rgba(255, 167, 163, 1.),
            );
            hand(rt, res, tiles, s, w, y + BAR);
        }
        y += BAR + body;
        if !s.opp_secrets.is_empty() {
            let body = aux as f32 * 22.;
            let limit = s.opp_secrets.len().saturating_sub(aux);
            let start = tiles.panel.start[1].min(limit);
            tiles.panel.start[1] = start;
            let hint = if limit > 0 && aux > 0 {
                format!("{}–{} / {} ↕", start + 1, start + aux, s.opp_secrets.len())
            } else {
                "悬停看候选".into()
            };
            bar(
                rt,
                res,
                tiles.panel,
                1,
                y,
                w,
                "奥秘",
                s.opp_secrets.len() as i32,
                &hint,
                rgba(222, 164, 255, 1.),
                body,
                limit,
            );
            y += BAR;
            if body > 0. {
                for secret in s.opp_secrets.iter().skip(start).take(aux) {
                    let names = &secret.possible_names;
                    let count = names.len();
                    let mut shown = count.min(3);
                    while shown > 1 && names[..shown].join(" / ").chars().count() as f32 * 12. > w - 76. {
                        shown -= 1;
                    }
                    let label = if count == 0 {
                        "待确认".into()
                    } else {
                        names[..shown].join(" / ")
                    };
                    draw_text(
                        rt,
                        &res.font_small,
                        &shorten(&label, ((w - 76.) / 12.) as usize),
                        12.,
                        y,
                        w - 76.,
                        22.,
                        cream(),
                    );
                    if count > shown {
                        draw_text(
                            rt,
                            &res.font_right,
                            &format!("+{}", count - shown),
                            w - 60.,
                            y,
                            48.,
                            22.,
                            rgba(222, 164, 255, 1.),
                        );
                    }
                    if count > 0 {
                        tiles.hits.push(CardHit {
                            id: format!("secret:{}:{}", secret.entity_id, count),
                            rect: D2D_RECT_F {
                                left: 0.,
                                top: y,
                                right: w,
                                bottom: y + 22.,
                            },
                        });
                    }
                    y += 22.;
                }
            }
        }
    } else if draft && !s.my_deck_remaining.is_empty() && !tiles.panel.folded[0] {
        curve(rt, res, s, w, y);
        y += 56.;
    } else if !draft {
        hand_cards.extend(s.my_hand.iter().map(DeckCardView::from));
    }
    let unknown = if !left && !draft {
        s.unidentified_deck_count()
    } else {
        0
    };
    let inserts = s.inserts(left);
    for i in [3, 0, 1, 5, 2, 4, 6] {
        if i == 6 && s.graveyard(left).is_empty() {
            continue;
        }
        let prediction = left && i == 0;
        let slot = section_slot(left, i);
        let forecast = &s.opponent.forecast;
        if (left && i == 1) || (prediction && forecast.title.is_empty()) || (draft && i != 0) {
            continue;
        }
        if i == 5 {
            y = table::board(rt, res, tiles, s, left, w, y, step, visible[i], slot);
            continue;
        }
        if i == 3 || i == 4 {
            let active = i == 3;
            let items = if active { &inserts.active } else { &inserts.history };
            if items.is_empty() {
                continue;
            }
            let limit = rows[i].saturating_sub(visible[i]);
            let start = tiles.panel.start[slot].min(limit);
            tiles.panel.start[slot] = start;
            let hint = if limit > 0 {
                format!("{}–{} / {} ↕", start + 1, start + visible[i], rows[i])
            } else if !active {
                "最近优先".into()
            } else if inserts.plagues > 0 {
                format!(
                    "{}疫病 ×{}",
                    if inserts.endless { "无尽" } else { "" },
                    inserts.plagues
                )
            } else if inserts.bombs > 0 {
                format!("炸弹 ×{}", inserts.bombs)
            } else {
                "已计入牌库".into()
            };
            let title = if !active {
                "其他去向"
            } else if left {
                "已知在库"
            } else {
                "牌库变动"
            };
            let count = items.iter().map(|r| r.card.total).sum();
            let accent = if active { rgba(255, 184, 127, 1.) } else { muted() };
            bar(
                rt,
                res,
                tiles.panel,
                slot,
                y,
                w,
                title,
                count,
                &hint,
                accent,
                step * visible[i] as f32,
                limit,
            );
            y += BAR;
            for item in items.iter().skip(start).take(visible[i]) {
                let cast = matches!(item.label, "抽到施放" | "已施放");
                let (ink, color) = if cast {
                    (rgba(92, 42, 46, 1.), rgba(255, 194, 147, 1.))
                } else {
                    (rgba(51, 51, 79, 1.), rgba(197, 210, 255, 1.))
                };
                let tag = if item.inferred && active {
                    "含推断"
                } else {
                    item.label
                };
                fill_round_rect(rt, PAD, y, 62., step - 1., 2., ink);
                draw_text(rt, &res.font_center_bold, tag, PAD, y, 62., step - 1., color);
                row(
                    rt,
                    res,
                    tiles,
                    PAD + 63.,
                    y,
                    w - PAD * 2. - 63.,
                    step - 1.,
                    &item.card,
                    false,
                );
                if let Some(hit) = tiles.hits.last_mut() {
                    hit.id = item.hover_id(left, active);
                    hit.rect.left = PAD;
                }
                y += step;
            }
            continue;
        }
        let cards: &[DeckCardView] = match i {
            6 => s.graveyard(left),
            0 if prediction => &forecast.rows,
            0 => &s.my_deck_remaining,
            1 => &hand_cards,
            _ if left => &s.opp_played_cards,
            _ => &s.my_played_cards,
        };
        let count = match i {
            0 if prediction && s.opponent.specified => cards.iter().map(|c| c.total).sum(),
            0 if draft || prediction => cards.len() as i32,
            0 => s.my_deck_count,
            1 => cards.len() as i32,
            _ => cards.iter().map(|c| c.total).sum(),
        };
        let (title, desc, accent) = match i {
            6 => (
                "墓地",
                if s.table.options.hide_grave_generated {
                    "原牌"
                } else {
                    "公开卡牌"
                },
                rgba(205, 176, 246, 1.),
            ),
            0 if prediction => (forecast.title.as_str(), "仅供参考", gold()),
            0 if draft => (
                "卡牌种类",
                if s.arena_draft.counts_pending() {
                    "数量待确认"
                } else if s.arena_draft.draft_mode == "DRAFTING" {
                    "选牌中"
                } else {
                    "竞技场"
                },
                gold(),
            ),
            0 => ("剩余卡牌", "下一抽概率", rgba(152, 207, 255, 1.)),
            1 => ("手牌", "从左到右", rgba(125, 224, 195, 1.)),
            _ if left && s.table.options.left_cost || !left && s.table.options.right_cost => {
                ("已打出", "费用升序", gold())
            }
            _ if left => ("已打出", "✦ 衍生", gold()),
            _ => ("已打出", "最近优先", gold()),
        };
        let limit = if tiles.panel.folded[slot] {
            0
        } else {
            rows[i].saturating_sub(visible[i])
        };
        let start = tiles.panel.start[slot].min(limit);
        tiles.panel.start[slot] = start;
        let hint = if limit > 0 {
            format!("{}–{} / {} ↕", start + 1, start + visible[i], rows[i])
        } else {
            desc.into()
        };
        let extra = if prediction && !tiles.panel.folded[slot] {
            20.
        } else {
            0.
        };
        let body = step * visible[i] as f32;
        bar(
            rt,
            res,
            tiles.panel,
            slot,
            y,
            w,
            title,
            count,
            &hint,
            accent,
            body + extra,
            limit,
        );
        y += BAR;
        if extra > 0. {
            draw_text(
                rt,
                &res.font_small,
                &shorten(&forecast.detail, ((w - 24.) / 10.) as usize),
                12.,
                y,
                w - 24.,
                extra,
                muted(),
            );
            y += extra;
        }
        for j in start..start + visible[i] {
            if !left
                && !draft
                && i == 0
                && !s.spent_rows().is_empty()
                && j >= cards.len() + usize::from(unknown > 0)
            {
                if let Some(card) = s.spent_rows().get(j - cards.len() - usize::from(unknown > 0)) {
                    row(rt, res, tiles, PAD, y, w - 2. * PAD, step - 1., card, false);
                    fill_round_rect(rt, PAD, y, w - 2. * PAD, step - 1., 0., rgba(16, 14, 22, 0.6));
                }
            } else if let Some(card) = cards.get(j) {
                let mut adjusted;
                let card = if draft && s.arena_draft.counts_pending() {
                    adjusted = card.clone();
                    adjusted.total = 0;
                    &adjusted
                } else {
                    card
                };
                row(
                    rt,
                    res,
                    tiles,
                    PAD,
                    y,
                    w - PAD * 2.,
                    step - 1.,
                    card,
                    i == 0 && !draft && (!prediction || card.draw_prob_pct > 0.),
                );
                if !left && !draft && i < 3 {
                    use crate::carddb::impact::Zone;
                    let zone = [Zone::Deck, Zone::Hand, Zone::Played][i];
                    let eid = if i == 1 { s.my_hand[j].id } else { 0 };
                    if i == 1 {
                        if let Some(hit) = tiles.hits.last_mut() {
                            hit.id = format!("hand:{eid}:{}", card.card_id);
                        }
                    }
                    if let Some(impact) = &tiles.panel.impact {
                        let source = i == 1 && eid == impact.source;
                        if source || impact.matches(zone, eid, &card.card_id) {
                            let color = if source { gold() } else { rgba(88, 245, 192, 1.) };
                            let h = step - 1.;
                            fill_round_rect(
                                rt,
                                PAD,
                                y,
                                w - PAD * 2.,
                                h,
                                2.,
                                D2D1_COLOR_F { a: 0.12, ..color },
                            );
                            stroke_round_rect(
                                rt,
                                PAD + 0.8,
                                y + 0.8,
                                w - PAD * 2. - 1.6,
                                h - 1.6,
                                2.,
                                1.5,
                                color,
                            );
                            fill_round_rect(rt, PAD, y, 4., h, 0., color);
                        }
                    }
                }
            } else {
                let msg = if unknown > 0 && i == 0 {
                    format!("还有 {unknown} 张未识别")
                } else if draft && !s.arena_draft.team_clicks.is_empty() {
                    "正在核对团队卡牌".into()
                } else if draft && s.arena_draft.team_preview {
                    "确认团队后同步套牌".into()
                } else if draft {
                    "等待选择第一张牌".into()
                } else if i == 0 {
                    "牌库已空".into()
                } else if i == 1 {
                    "暂无手牌".into()
                } else {
                    "本局尚无公开出牌".into()
                };
                draw_text(rt, &res.font_small, &msg, 12., y, w - 24., step, muted());
            }
            y += step;
        }
        if limit > 0 {
            let thumb = body * visible[i] as f32 / rows[i] as f32;
            let pos = (body - thumb) * start as f32 / limit as f32;
            fill_round_rect(rt, w - 3.5, y - body + pos, 2.5, thumb, 1., accent);
        }
    }
    stroke_round_rect(rt, 0.5, 0.5, w - 1., h - 1., 3., 1., rgba(214, 183, 149, 0.3));
    unsafe { rt.EndDraw(None, None) }
}

#[cfg(test)]
mod tests;
