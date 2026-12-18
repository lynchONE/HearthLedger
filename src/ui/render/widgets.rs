//! Firestone 独立局内悬浮小组件绘制：
//! 1. 独立奥秘助手浮窗（secrets-helper）
//! 2. 独立回合计时器浮窗（turn-timer-widget）
//! 3. 独立圆形计数器（generic-counter / attack-counter）
//! 4. 顶部对手手牌双圆叠加标记（opponent-card-turn-number + opponent-card-info-id）
use super::decks::{collect_counters, draw_counter_icon, shorten, CounterBadge};
use super::theme::*;
use super::*;
use crate::gamestate::OpponentHandCard;
use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED;

/// 奥秘助手单条候选（包含所属职业与是否仍有效）
#[derive(Clone, Debug)]
pub struct SecretCardItem {
    pub card: DeckCardView,
    pub class_id: String,
    pub valid: bool,
}

pub const SECRETS_HEAD_H: f32 = 28.0;

pub fn secrets_ideal_height(items: &[SecretCardItem]) -> f32 {
    (SECRETS_HEAD_H + items.len() as f32 * CARD_STEP).min(260.0)
}

/// 绘制独立奥秘助手浮窗（宽 227 DIP，直角深蓝底，已排除项沉底变暗）
pub fn render_secrets_helper(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    tiles: &mut TileRenderer<'_>,
    items: &[SecretCardItem],
    secret_count: usize,
    color_mana_cost: bool,
    w: f32,
    h: f32,
) -> Result<(), windows::core::Error> {
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&c7()));
    }
    let cur = tiles.panel.cursor;
    if tiles.panel.minimized {
        draw_secrets_minimized_widget(rt, res, w, h, secret_count, cur.is_some());
        return unsafe { rt.EndDraw(None, None) };
    }
    fill_rect(rt, 0.0, 0.0, w, SECRETS_HEAD_H, c7());
    stroke_rect(rt, 0.0, 0.0, w, SECRETS_HEAD_H, 1.0, c1());
    let valid_n = items.iter().filter(|i| i.valid).count();
    let title = format!("奥秘助手 ({secret_count} · {valid_n})");
    draw_text(
        rt,
        &res.font_title_fs,
        &title,
        8.0,
        0.0,
        (w - SECRETS_HEAD_H * 2.0 - 8.0).max(20.0),
        SECRETS_HEAD_H,
        c1(),
    );
    // 最小化 —（28×28，位于 × 左侧）
    let mx = w - SECRETS_HEAD_H * 2.0;
    if pt_in(cur, mx, 0.0, SECRETS_HEAD_H, SECRETS_HEAD_H) {
        fill_rect(rt, mx, 1.0, SECRETS_HEAD_H, SECRETS_HEAD_H - 2.0, c4());
    }
    let mcx = mx + SECRETS_HEAD_H * 0.5;
    let mcy = SECRETS_HEAD_H * 0.5 + 2.0;
    draw_line(rt, (mcx - 4.5, mcy), (mcx + 4.5, mcy), 1.4, c1());
    // 右侧关闭 ×（28×28）
    let bx = w - SECRETS_HEAD_H;
    let hovered_close = pt_in(cur, bx, 0.0, SECRETS_HEAD_H, SECRETS_HEAD_H);
    let fg = if hovered_close {
        fill_rect(rt, bx, 1.0, SECRETS_HEAD_H - 1.0, SECRETS_HEAD_H - 2.0, c1());
        c6()
    } else {
        c1()
    };
    let cx = bx + SECRETS_HEAD_H * 0.5;
    let cy = SECRETS_HEAD_H * 0.5;
    draw_line(rt, (cx - 4.0, cy - 4.0), (cx + 4.0, cy + 4.0), 1.4, fg);
    draw_line(rt, (cx - 4.0, cy + 4.0), (cx + 4.0, cy - 4.0), 1.4, fg);

    let list_top = SECRETS_HEAD_H;
    let list_h = (h - list_top).max(0.0);
    let content_h = items.len() as f32 * CARD_STEP;
    let max_scroll = (content_h - list_h).max(0.0);
    tiles.panel.list_top = list_top;
    tiles.panel.list_bottom = h;
    tiles.panel.max_scroll = max_scroll;
    tiles.panel.scroll_y = tiles.panel.scroll_y.clamp(0.0, max_scroll);
    let scroll_y = tiles.panel.scroll_y;

    let clip = D2D_RECT_F {
        left: 0.0,
        top: list_top,
        right: w,
        bottom: h,
    };
    unsafe {
        rt.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
    }
    let mut y = list_top - scroll_y;
    for item in items {
        if y + CARD_STEP > list_top && y < h {
            let vis_top = y.max(list_top);
            let vis_bot = (y + CARD_H).min(h);
            let hovered = cur.is_some_and(|(px, py)| px >= 0.0 && px < w && py >= vis_top && py < vis_bot);
            draw_firestone_card(
                rt,
                res,
                tiles,
                0.0,
                y,
                w,
                CARD_H,
                &item.card,
                CardDrawOpts {
                    color_mana_cost,
                    badges: CardBadges {
                        count: 1,
                        legendary: item.card.rarity.eq_ignore_ascii_case("LEGENDARY"),
                        ..Default::default()
                    },
                    dim: if item.valid { DimKind::None } else { DimKind::Dim },
                    highlight: 0,
                    hovered,
                    show_prob: false,
                    class_accent: Some(&item.class_id),
                    right_tag: None,
                    ..Default::default()
                },
            );
            if vis_bot > vis_top && !item.card.card_id.is_empty() {
                tiles.hits.push(CardHit {
                    id: item.card.card_id.clone(),
                    rect: D2D_RECT_F {
                        left: 0.0,
                        top: vis_top,
                        right: w,
                        bottom: vis_bot,
                    },
                });
            }
        }
        y += CARD_STEP;
    }
    if max_scroll > 0.5 && list_h > 20.0 {
        let th = ((list_h * list_h) / content_h).clamp(20.0, 80.0_f32.min(list_h));
        let ty = list_top + (list_h - th) * (scroll_y / max_scroll);
        fill_rect(rt, w - 3.5, ty, 2.5, th, if cur.is_some() { c1() } else { c3() });
    }
    unsafe {
        rt.PopAxisAlignedClip();
        rt.EndDraw(None, None)
    }
}

fn fmt_mmss(secs: u64) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

/// 绘制独立回合计时器浮窗（164×92 DIP，对照 Firestone `turn-timer-widget.component.scss`）
pub fn render_turn_timer(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    s: &GameSnapshot,
    w: f32,
    h: f32,
) -> Result<(), windows::core::Error> {
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&c7()));
    }
    fill_round_rect(rt, 0.0, 0.0, w, h, 10.0, c7());
    stroke_round_rect(rt, 0.5, 0.5, w - 1.0, h - 1.0, 10.0, 1.0, c4());

    let (match_secs, my_total, opp_total, my_curr, opp_curr) = s.timer_stats();
    let turn = s.display_turn().max(1);
    // 顶部：回合数 + 总时长
    draw_text_outline(
        rt,
        &res.font_small,
        &format!("第 {turn} 回合"),
        12.0,
        4.0,
        w * 0.5,
        20.0,
        c1(),
        c7(),
    );
    draw_text_outline(
        rt,
        &res.font_right_fs,
        &fmt_mmss(match_secs),
        w * 0.45,
        4.0,
        w * 0.55 - 12.0,
        20.0,
        c1(),
        c7(),
    );

    let my_name = if s.table.options.privacy || s.my_name.is_empty() {
        "我方"
    } else {
        s.my_name.as_str()
    };
    let opp_name = if s.table.options.privacy || s.opp_name.is_empty() {
        "对手"
    } else {
        s.opp_name.as_str()
    };
    let show_fuse = s.table.options.show_fuse;
    let col_w = (w - 28.0) * 0.5;
    for (i, (name, curr, total)) in [(my_name, my_curr, my_total), (opp_name, opp_curr, opp_total)]
        .into_iter()
        .enumerate()
    {
        let x = 10.0 + i as f32 * (col_w + 8.0);
        let active = curr.is_some();
        let fg = if active { c1() } else { c2() };
        draw_text_outline(
            rt,
            &res.font_tiny_center,
            &shorten(name, 5),
            x,
            26.0,
            col_w,
            16.0,
            fg,
            c7(),
        );
        let curr_txt = curr.map(fmt_mmss).unwrap_or_else(|| "-".to_string());
        draw_text_outline(rt, &res.font_badge_num, &curr_txt, x, 43.0, col_w, 18.0, fg, c7());
        if active && show_fuse {
            let pct = (curr.unwrap_or(0) as f32 / 75.0).clamp(0.0, 1.0);
            fill_rect(rt, x + 4.0, 62.0, (col_w - 8.0).max(8.0), 2.0, c3());
            fill_rect(rt, x + 4.0, 62.0, (col_w - 8.0).max(8.0) * pct, 2.0, gold());
        }
        let tot_txt = if total > 0 { fmt_mmss(total) } else { "-".to_string() };
        draw_text_outline(rt, &res.font_tiny_center, &tot_txt, x, 67.0, col_w, 18.0, c2(), c7());
    }
    unsafe { rt.EndDraw(None, None) }
}

// ── 独立圆形计数器（Firestone `generic-counter` + `attack-counter`）─────────
const COUNTER_D: f32 = 48.0;
const COUNTER_R: f32 = COUNTER_D * 0.5; // 24.0
const COUNTER_GAP: f32 = 8.0;
const COUNTER_TOP_PAD: f32 = 12.0; // 顶部突出圆形数字/图标徽章空间
const COUNTER_BADGE_H: f32 = 20.0;

pub fn counters_window_size(s: &GameSnapshot, left: bool) -> (usize, f32, f32) {
    let items = collect_counters(s, left);
    let n = items.len();
    if n == 0 {
        return (0, 0.0, 0.0);
    }
    let w = n as f32 * COUNTER_D + (n - 1) as f32 * COUNTER_GAP + 6.0;
    let h = COUNTER_TOP_PAD + COUNTER_D + 4.0;
    (n, w, h)
}

/// 返回每个计数器的 `(中心x, 中心y, 半径r, 顶部徽章矩形)`（供 Win32 窗口裁剪区域复用）
pub fn counter_geometries(items: &[CounterBadge]) -> Vec<(f32, f32, f32, (f32, f32, f32, f32))> {
    items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let cx = 3.0 + i as f32 * (COUNTER_D + COUNTER_GAP) + COUNTER_R;
            let cy = COUNTER_TOP_PAD + COUNTER_R;
            let bw = if item.is_attack {
                22.0
            } else {
                (item.value.len() as f32 * 7.2 + 8.0).max(20.0)
            };
            let bx = cx - bw * 0.5;
            let by = cy - COUNTER_R - COUNTER_BADGE_H * 0.45;
            (cx, cy, COUNTER_R, (bx, by, bw, COUNTER_BADGE_H))
        })
        .collect()
}

pub fn render_counters(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    tiles: &mut TileRenderer<'_>,
    s: &GameSnapshot,
    left: bool,
) -> Result<(), windows::core::Error> {
    let items = collect_counters(s, left);
    let geoms = counter_geometries(&items);
    let side = if left { "left" } else { "right" };
    let cur = tiles.panel.cursor;
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&c7()));
    }
    for (item, (cx, cy, r, (bx, by, bw, bh))) in items.iter().zip(geoms) {
        let hovered = cur.is_some_and(|(px, py)| {
            px >= cx - r && px <= cx + r && py >= by && py <= cy + r
        });
        let ring = if hovered { gold() } else { item.border };
        if item.is_attack {
            // attack-counter.component.scss：径向靛蓝圆 + 3px #9fb6d7 框 + 圆内大数字 + 顶部交叉剑圆
            fill_radial_circle(rt, cx, cy, r - 1.0, rgba(0x30, 0x23, 0x80, 1.0), rgba(0x18, 0x18, 0x2b, 1.0));
            stroke_circle(rt, cx, cy, r - 1.5, 3.0, ring);
            draw_text(rt, &res.font_mana, &item.value, cx - r, cy - 10.0, r * 2.0, 22.0, c1());
            let bcx = bx + bw * 0.5;
            let bcy = by + bh * 0.5;
            fill_circle(rt, bcx, bcy, bh * 0.5, ring);
            draw_counter_icon(rt, 0, bcx, bcy, 5.5, c7());
        } else {
            // generic-counter：圆形裁剪卡图（或矢量图标）+ 3.5px 彩色框 + 顶部居中突出圆/胶囊数字
            fill_circle(rt, cx, cy, r - 1.0, c6());
            let (bmp_opt, _) = get_tile_pair(rt, tiles, item.art_id);
            if let Some(ref bmp) = bmp_opt {
                fill_bitmap_circle(rt, bmp, cx, cy, r - 3.0, 1.15);
            } else {
                fill_radial_circle(rt, cx, cy, r - 2.5, c5(), c7());
                draw_counter_icon(rt, item.slot, cx, cy + 1.0, 10.5, ring);
            }
            stroke_circle(rt, cx, cy, r - 1.75, 3.5, ring);
            fill_round_rect(rt, bx, by, bw, bh, bh * 0.5, ring);
            draw_text(rt, &res.font_tiny_center, &item.value, bx, by - 0.5, bw, bh, c7());
        }
        tiles.hits.push(CardHit {
            id: format!("counter:{side}:{}", item.slot),
            rect: D2D_RECT_F {
                left: cx - r,
                top: by.max(0.0),
                right: cx + r,
                bottom: cy + r,
            },
        });
    }
    unsafe { rt.EndDraw(None, None) }
}

// ── 顶部对手手牌双圆叠加标记（opponent-card-turn-number + opponent-card-info-id）
pub const OPP_CIRCLE_R: f32 = 12.5; // 25×25 直径
pub const OPP_SUB_DX: f32 = 13.0;
pub const OPP_SUB_DY: f32 = 14.5;

pub fn has_opp_info_circle(c: &OpponentHandCard) -> bool {
    c.is_coin
        || c.is_created
        || !c.known_id.is_empty()
        || c.clue.forged
        || c.clue.returned
        || c.clue.transformed
        || !c.clue.rule.is_empty()
        || !c.clue.changes.is_empty()
}

/// 返回第 slot 张对手手牌的 `(主圆心, 可选次圆心)`
pub fn opp_hand_circle_centers(width: f32, slot: usize, n: usize, has_sub: bool) -> ((f32, f32), Option<(f32, f32)>) {
    let r = opponent_bounds(width, slot, n);
    let cx = (r.left + r.right) * 0.5;
    let mcx = if has_sub { (cx - 4.0).max(OPP_CIRCLE_R + 1.0) } else { cx };
    let mcy = r.top + OPP_CIRCLE_R + 1.0;
    let sub = if has_sub {
        Some(((mcx + OPP_SUB_DX).min(width - OPP_CIRCLE_R - 1.0), mcy + OPP_SUB_DY))
    } else {
        None
    };
    ((mcx, mcy), sub)
}

/// 绘制 Firestone 标志性双圆叠加对手手牌标记
pub fn render_opponent_hand_badges(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    tiles: &mut TileRenderer<'_>,
    hand: &[OpponentHandCard],
    width: f32,
    opt: &crate::match_info::Options,
) {
    let n = hand.len();
    for (i, c) in hand.iter().enumerate() {
        let has_sub = has_opp_info_circle(c);
        let ((mcx, mcy), sub) = opp_hand_circle_centers(width, i, n, has_sub);
        // 1. 次圆（右下叠加，显示卡图或线索图标；有 buff/线索时金框 #ffb948）
        if let Some((scx, scy)) = sub {
            let buffed = opt.show_opp_buff_in_hand && (!c.clue.changes.is_empty() || !c.clue.rule.is_empty());
            let ring = if buffed { gold() } else { c1() };
            fill_circle(rt, scx, scy, OPP_CIRCLE_R, c7());
            let (bmp_opt, _) = if !c.known_id.is_empty() && !c.is_coin {
                get_tile_pair(rt, tiles, &c.known_id)
            } else if !c.clue.source_id.is_empty() && c.known_id.is_empty() {
                get_tile_pair(rt, tiles, &c.clue.source_id)
            } else {
                (None, None)
            };
            if let Some(ref bmp) = bmp_opt {
                fill_bitmap_circle(rt, bmp, scx, scy, OPP_CIRCLE_R - 1.8, 1.35);
            } else if c.is_coin {
                fill_circle(rt, scx + 1.0, scy + 1.0, 6.2, gold());
                stroke_circle(rt, scx + 1.0, scy + 1.0, 6.2, 1.0, rgba(0x88, 0x50, 0x09, 1.0));
                draw_text(rt, &res.font_tiny_center, "币", scx - 7.0, scy - 7.0, 16.0, 16.0, c7());
            } else {
                draw_text(
                    rt,
                    &res.font_tiny_center,
                    c.symbol(),
                    scx - 8.5,
                    scy - 8.0,
                    20.0,
                    20.0,
                    ring,
                );
            }
            stroke_circle(rt, scx, scy, OPP_CIRCLE_R - 1.0, 2.0, ring);
        }
        // 2. 主圆（左上，25×25 深蓝圆 + 2px #9fb6d7 框 + 回合数/M/换）
        if opt.show_opp_turn_draw {
            fill_circle(rt, mcx, mcy, OPP_CIRCLE_R, c7());
            stroke_circle(rt, mcx, mcy, OPP_CIRCLE_R - 1.0, 2.0, c1());
            let turn_txt = if c.is_coin {
                "C".to_string()
            } else if c.clue.replaced {
                "换".to_string()
            } else if c.drawn_turn <= 0 {
                "M".to_string()
            } else {
                ((c.drawn_turn + 1) / 2).to_string()
            };
            draw_text(
                rt,
                &res.font_badge_num,
                &turn_txt,
                mcx - OPP_CIRCLE_R,
                mcy - OPP_CIRCLE_R - 0.5,
                OPP_CIRCLE_R * 2.0,
                OPP_CIRCLE_R * 2.0,
                c1(),
            );
        }
        // 3. 次圆边缘 13×13 迷你子徽章（右下：衍生礼盒/效果抽牌箭头；左下：锻造锤/同源序号）
        if let Some((scx, scy)) = sub {
            let mr = 6.2;
            let show_gift = c.is_created && !c.is_coin;
            let show_draw = !show_gift && c.drawn_by_effect;
            if show_gift || show_draw {
                let bx = (scx + 8.6).min(width - mr - 0.5);
                let by = scy + 8.6;
                fill_circle(rt, bx, by, mr, c7());
                stroke_circle(rt, bx, by, mr - 0.5, 1.15, c1());
                if show_gift {
                    stroke_rect(rt, bx - 2.6, by - 1.0, 5.2, 3.6, 0.95, c1());
                    draw_line(rt, (bx - 3.0, by - 1.4), (bx + 3.0, by - 1.4), 0.95, c1());
                    draw_line(rt, (bx, by - 2.4), (bx, by + 2.6), 0.95, gold());
                } else {
                    draw_line(rt, (bx, by - 2.8), (bx, by + 2.8), 1.1, c1());
                    draw_line(rt, (bx - 2.2, by + 0.6), (bx, by + 2.8), 1.1, c1());
                    draw_line(rt, (bx + 2.2, by + 0.6), (bx, by + 2.8), 1.1, c1());
                }
            }
            let show_seq = opt.show_opp_seq_info && c.seq_index > 0;
            if c.clue.forged || show_seq {
                let bx = (scx - 8.6).max(mr + 0.5);
                let by = scy + 8.6;
                let col = if c.clue.forged { gold() } else { c1() };
                fill_circle(rt, bx, by, mr, c7());
                stroke_circle(rt, bx, by, mr - 0.5, 1.15, col);
                if c.clue.forged {
                    draw_line(rt, (bx - 2.2, by + 2.4), (bx + 1.4, by - 1.2), 1.2, gold());
                    draw_line(rt, (bx - 0.2, by - 2.8), (bx + 2.8, by + 0.2), 2.1, gold());
                } else {
                    draw_text(
                        rt,
                        &res.font_tiny_center,
                        &c.seq_index.to_string(),
                        bx - mr,
                        by - mr - 0.5,
                        mr * 2.0,
                        mr * 2.0,
                        gold(),
                    );
                }
            }
        }
        // 命中区覆盖主圆、次圆与迷你子徽章并集
        let left = (mcx - OPP_CIRCLE_R).min(sub.map_or(f32::MAX, |(sx, _)| sx - 15.0));
        let top = mcy - OPP_CIRCLE_R;
        let right = sub.map_or(mcx + OPP_CIRCLE_R, |(sx, _)| (sx + 15.0).min(width));
        let bottom = sub.map_or(mcy + OPP_CIRCLE_R, |(_, sy)| sy + 15.0);
        tiles.hits.push(CardHit {
            id: c.hover_id(),
            rect: D2D_RECT_F {
                left,
                top,
                right,
                bottom,
            },
        });
    }
}

// ── 战场随从/地标/武器入场顺序角标（#1/#2，全局亡语结算顺序）────────────────
pub const BOARD_ORDER_R: f32 = 11.0;

/// 返回 `(cx, cy, order_1based, is_enemy)`（DIP 坐标，相对于游戏客户区）
pub fn board_order_positions(s: &GameSnapshot, dip_w: f32, dip_h: f32) -> Vec<(f32, f32, u32, bool)> {
    if !s.in_match() || s.is_mulligan || !s.table.options.show_board_order || dip_w < 100.0 || dip_h < 100.0 {
        return Vec::new();
    }
    let cx0 = dip_w * 0.5;
    let pitch = dip_h * 0.130;
    let mut entries: Vec<(u32, i32, f32, f32, bool)> = Vec::new();
    for is_enemy in [true, false] {
        let rows = s.raw_field(is_enemy);
        let mut units: Vec<_> = rows
            .iter()
            .filter(|r| matches!(r.kind, "随从" | "地标"))
            .collect();
        units.sort_by_key(|r| (r.position, r.entity));
        let n = units.len();
        let y = if is_enemy { dip_h * 0.32 } else { dip_h * 0.505 };
        for (i, r) in units.into_iter().enumerate() {
            let slot_x = cx0 + (i as f32 - (n as f32 - 1.0) * 0.5) * pitch;
            let x = (slot_x - pitch * 0.27).clamp(BOARD_ORDER_R + 2.0, dip_w - BOARD_ORDER_R - 2.0);
            entries.push((r.sequence, r.entity, x, y, is_enemy));
        }
        if s.table.options.show_weapon_board_order {
            if let Some(wp) = rows.iter().find(|r| r.kind == "武器") {
                let x = (cx0 - dip_h * 0.135).clamp(BOARD_ORDER_R + 2.0, dip_w - BOARD_ORDER_R - 2.0);
                let y = if is_enemy { dip_h * 0.235 } else { dip_h * 0.77 };
                entries.push((wp.sequence, wp.entity, x, y, is_enemy));
            }
        }
    }
    entries.sort_by_key(|&(seq, eid, _, _, _)| (if seq == 0 { u32::MAX } else { seq }, eid));
    entries
        .into_iter()
        .enumerate()
        .map(|(idx, (_, _, x, y, is_enemy))| (x, y, idx as u32 + 1, is_enemy))
        .collect()
}

pub fn render_board_order(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    s: &GameSnapshot,
    w: f32,
    h: f32,
) -> Result<(), windows::core::Error> {
    let pts = board_order_positions(s, w, h);
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&c7()));
    }
    for (cx, cy, order, is_enemy) in pts {
        let ring = if is_enemy { gold() } else { c1() };
        fill_circle(rt, cx, cy, BOARD_ORDER_R, c7());
        stroke_circle(rt, cx, cy, BOARD_ORDER_R - 1.0, 2.0, ring);
        draw_text(
            rt,
            &res.font_tiny_center,
            &order.to_string(),
            cx - BOARD_ORDER_R,
            cy - BOARD_ORDER_R - 0.5,
            BOARD_ORDER_R * 2.0,
            BOARD_ORDER_R * 2.0,
            ring,
        );
    }
    unsafe { rt.EndDraw(None, None) }
}

// ── 非标准资源上限角标（最大法力 ≠ 10 或最大生命 ≠ 30，如古夫/音响工程师/雷纳索尔王子）
const RES_PILL_H: f32 = 24.0;
const RES_PILL_GAP: f32 = 6.0;

/// 返回 `(文案, 是否敌方, 是否生命上限)`
pub fn max_resources_pills(s: &GameSnapshot) -> Vec<(String, bool, bool)> {
    if !s.in_match() || !s.table.options.show_max_resources {
        return Vec::new();
    }
    let mut out = Vec::new();
    if s.my_max_mana_cap != 10 {
        out.push((format!("我方费上限 {}", s.my_max_mana_cap), false, false));
    }
    if s.my_hero_max_hp != 30 {
        out.push((format!("我方血上限 {}", s.my_hero_max_hp), false, true));
    }
    if s.opp_max_mana_cap != 10 {
        out.push((format!("对手费上限 {}", s.opp_max_mana_cap), true, false));
    }
    if s.opp_hero_max_hp != 30 {
        out.push((format!("对手血上限 {}", s.opp_hero_max_hp), true, true));
    }
    out
}

pub fn max_resources_geometries(pills: &[(String, bool, bool)]) -> Vec<(f32, f32, f32, f32)> {
    let mut x = 2.0_f32;
    let mut out = Vec::with_capacity(pills.len());
    for (txt, _, _) in pills {
        let w = (txt.chars().count() as f32 * 9.8 + 18.0).max(82.0);
        out.push((x, 2.0, w, RES_PILL_H));
        x += w + RES_PILL_GAP;
    }
    out
}

pub fn max_resources_window_size(s: &GameSnapshot) -> (usize, f32, f32) {
    let pills = max_resources_pills(s);
    if pills.is_empty() {
        return (0, 0.0, 0.0);
    }
    let geoms = max_resources_geometries(&pills);
    let total_w = geoms.last().map_or(0.0, |&(x, _, w, _)| x + w + 2.0);
    (pills.len(), total_w, RES_PILL_H + 4.0)
}

pub fn render_max_resources(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    s: &GameSnapshot,
) -> Result<(), windows::core::Error> {
    let pills = max_resources_pills(s);
    let geoms = max_resources_geometries(&pills);
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&c7()));
    }
    for ((txt, is_enemy, is_hp), (x, y, w, h)) in pills.into_iter().zip(geoms) {
        let border = if is_hp {
            if is_enemy { rgba(0xff, 0x6b, 0x6b, 1.0) } else { rgba(0x61, 0xe8, 0x8c, 1.0) }
        } else if is_enemy {
            gold()
        } else {
            rgba(0x55, 0xa8, 0xff, 1.0)
        };
        let r = h * 0.5;
        fill_round_rect(rt, x, y, w, h, r, c7());
        stroke_round_rect(rt, x + 0.5, y + 0.5, w - 1.0, h - 1.0, r - 0.5, 1.5, border);
        draw_text(rt, &res.font_tiny_center, &txt, x, y - 0.5, w, h, c1());
    }
    unsafe { rt.EndDraw(None, None) }
}

// ── 独立任务进度浮窗（Firestone `quests-widget`）─────────────────────────────
pub fn quests_window_size(s: &GameSnapshot) -> (usize, f32, f32) {
    let n = s.quests.iter().filter(|q| !q.completed).count().min(4);
    if n == 0 {
        return (0, 0.0, 0.0);
    }
    (n, 227.0, 26.0 + n as f32 * 28.0 + 4.0)
}

pub fn render_quests_widget(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    s: &GameSnapshot,
    w: f32,
    h: f32,
) -> Result<(), windows::core::Error> {
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&c7()));
    }
    fill_rect(rt, 0.0, 0.0, w, h, c7());
    stroke_rect(rt, 0.0, 0.0, w, h, 1.0, c1());
    fill_rect(rt, 0.0, 0.0, w, 26.0, c6());
    draw_line(rt, (0.0, 25.5), (w, 25.5), 1.0, c1());
    draw_text(rt, &res.font_title_fs, "每日 / 每周任务", 8.0, 0.0, w - 16.0, 26.0, c1());
    let mut y = 29.0;
    for q in s.quests.iter().filter(|q| !q.completed).take(4) {
        let rw = w - 12.0;
        fill_rect(rt, 6.0, y, rw, 24.0, c6());
        let ratio = if q.target > 0 {
            (q.current as f32 / q.target as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if ratio > 0.01 {
            fill_rect(rt, 6.0, y, rw * ratio, 24.0, c5());
        }
        stroke_rect(rt, 6.0, y, rw, 24.0, 1.0, c3());
        draw_text(rt, &res.font_small, &shorten(&q.name, 13), 11.0, y, rw - 52.0, 24.0, c1());
        draw_text(
            rt,
            &res.font_right_fs,
            &format!("{}/{}", q.current, q.target),
            w - 56.0,
            y,
            46.0,
            24.0,
            gold(),
        );
        y += 28.0;
    }
    unsafe { rt.EndDraw(None, None) }
}

// ── 竞技场当前轮次战绩浮窗（Firestone `arena-current-session-widget`）─────────
#[derive(Clone, Debug, Default)]
pub struct ArenaSessionSummary {
    pub wins: u32,
    pub losses: u32,
    pub recent: Vec<(String, bool)>,
}

pub fn arena_session_window_size() -> (f32, f32) {
    (204.0, 62.0)
}

fn class_short_cn(cls: &str) -> &'static str {
    match cls.to_ascii_uppercase().as_str() {
        "WARRIOR" => "战",
        "HUNTER" => "猎",
        "DRUID" => "德",
        "SHAMAN" => "萨",
        "ROGUE" => "贼",
        "MAGE" => "法",
        "PALADIN" => "骑",
        "PRIEST" => "牧",
        "WARLOCK" => "术",
        "DEMONHUNTER" => "瞎",
        "DEATHKNIGHT" => "死",
        _ => "?",
    }
}

pub fn render_arena_session_widget(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    session: &ArenaSessionSummary,
    w: f32,
    h: f32,
) -> Result<(), windows::core::Error> {
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&c7()));
    }
    fill_round_rect(rt, 0.0, 0.0, w, h, 8.0, c7());
    stroke_round_rect(rt, 0.5, 0.5, w - 1.0, h - 1.0, 7.5, 1.0, c1());
    draw_text(rt, &res.font_small, "本轮竞技场", 10.0, 4.0, 78.0, 22.0, c1());
    let score = format!("{} 胜 - {} 负", session.wins, session.losses);
    let score_col = if session.wins >= session.losses {
        rgb(WIN_GREEN, 1.0)
    } else {
        rgba(0xff, 0x6b, 0x6b, 1.0)
    };
    draw_text(rt, &res.font_right_fs, &score, 88.0, 4.0, w - 98.0, 22.0, score_col);
    draw_line(rt, (8.0, 28.0), (w - 8.0, 28.0), 1.0, c4());
    if session.recent.is_empty() {
        draw_text(rt, &res.font_tiny_center, "尚未记录本轮对局", 8.0, 32.0, w - 16.0, 24.0, c2());
    } else {
        let n = session.recent.len().min(6);
        let step = 28.0;
        let start_x = (w - (n as f32 * step - 6.0)) * 0.5 + 11.0;
        let cy = 44.0;
        for (i, (cls, won)) in session.recent.iter().rev().take(6).rev().enumerate() {
            let cx = start_x + i as f32 * step;
            let ring = if *won { rgb(WIN_GREEN, 1.0) } else { rgba(0xff, 0x6b, 0x6b, 1.0) };
            let fill = if *won { rgba(0x10, 0x35, 0x20, 1.0) } else { rgba(0x3a, 0x12, 0x18, 1.0) };
            fill_circle(rt, cx, cy, 11.0, fill);
            stroke_circle(rt, cx, cy, 10.5, 1.5, ring);
            draw_text(rt, &res.font_tiny_center, class_short_cn(cls), cx - 10.0, cy - 10.0, 20.0, 20.0, c1());
        }
    }
    unsafe { rt.EndDraw(None, None) }
}
