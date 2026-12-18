//! Firestone 记牌器主题色板（对照 Zero-to-Heroes/firestone `0a30f06` `decktracker-theme.scss`）
//! 与共用 Direct2D 矢量绘制原语：26 DIP 记牌条、23×23 双框状态徽章、8 向描边文字、圆形卡图与最小化圆标。
use super::*;
use crate::carddb::tiles::{BLUR_H, BLUR_W};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
    D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U,
};
use windows::core::Interface;
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1Brush, ID2D1RadialGradientBrush, ID2D1RenderTarget,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_BRUSH_PROPERTIES,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_BRUSH_PROPERTIES,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
    D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
};
use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, DWRITE_MEASURING_MODE_NATURAL};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Foundation::Numerics::Matrix3x2;

// ── Firestone decktracker-theme.scss 精确色值 ────────────────────────────────
pub const C1: (u8, u8, u8) = (0x9f, 0xb6, 0xd7); // #9fb6d7 主冰蓝文字与边框
pub const C2: (u8, u8, u8) = (0x76, 0x7f, 0xaf); // #767faf 次级蓝灰
pub const C3: (u8, u8, u8) = (0x5a, 0x5f, 0x87); // #5a5f87 滚动条/进度轨/淡框
pub const C4: (u8, u8, u8) = (0x30, 0x33, 0x52); // #303352 按钮悬停/默认法力块
pub const C5: (u8, u8, u8) = (0x1f, 0x21, 0x42); // #1f2142 手牌牌库计数胶囊底
pub const C6: (u8, u8, u8) = (0x10, 0x15, 0x30); // #101530 卡条底色
pub const C7: (u8, u8, u8) = (0x07, 0x08, 0x1f); // #07081f 极深午夜蓝底

pub const CARD_NAME_HEX: (u8, u8, u8) = (0xff, 0xe3, 0xba); // #ffe3ba 卡名
pub const OUTLINE_HEX: (u8, u8, u8) = (0x18, 0x18, 0x18); // #181818 卡名 1px 描边
pub const BADGE_BG_HEX: (u8, u8, u8) = (0x13, 0x10, 0x10); // #131010 双框小方块底
pub const GOLD_HEX: (u8, u8, u8) = (0xff, 0xb9, 0x48); // #ffb948 强调/烧绳/Buff金
pub const WIN_GREEN: (u8, u8, u8) = (0x61, 0xff, 0x47); // #61ff47 胜利/复制成功绿

// ── Firestone 精确几何尺寸 (DIP) ─────────────────────────────────────────────
pub const CONTROL_H: f32 = 30.0;
pub const TITLE_H: f32 = 30.0;
pub const RECAP_W: f32 = 120.0; // 两个 60×30 方块
pub const RUNES_H: f32 = 36.0;
pub const ZONE_H: f32 = 30.0;
pub const SUB_H: f32 = 24.0;
pub const CARD_H: f32 = 26.0;
pub const CARD_GAP: f32 = 2.0;
pub const CARD_STEP: f32 = CARD_H + CARD_GAP; // 28.0
pub const MANA_W: f32 = 30.0;
pub const BADGE_SIZE: f32 = 23.0;
pub const MIN_ICON_SIZE: f32 = 56.0;

#[inline]
pub fn rgb(c: (u8, u8, u8), a: f32) -> D2D1_COLOR_F {
    rgba(c.0, c.1, c.2, a)
}

#[inline]
pub fn c1() -> D2D1_COLOR_F {
    rgb(C1, 1.0)
}
#[inline]
pub fn c2() -> D2D1_COLOR_F {
    rgb(C2, 1.0)
}
#[inline]
pub fn c3() -> D2D1_COLOR_F {
    rgb(C3, 1.0)
}
#[inline]
pub fn c4() -> D2D1_COLOR_F {
    rgb(C4, 1.0)
}
#[inline]
pub fn c5() -> D2D1_COLOR_F {
    rgb(C5, 1.0)
}
#[inline]
pub fn c6() -> D2D1_COLOR_F {
    rgb(C6, 1.0)
}
#[inline]
pub fn c7() -> D2D1_COLOR_F {
    rgb(C7, 1.0)
}
#[inline]
pub fn gold() -> D2D1_COLOR_F {
    rgb(GOLD_HEX, 1.0)
}

#[inline]
pub fn pt_in(pt: Option<(f32, f32)>, x: f32, y: f32, w: f32, h: f32) -> bool {
    pt.is_some_and(|(px, py)| px >= x && px < x + w && py >= y && py < y + h)
}

/// Firestone `.color-mana-cost` 稀有度法力块背景色与文字色
pub fn mana_colors(rarity: &str, color_mana_cost: bool) -> (D2D1_COLOR_F, D2D1_COLOR_F) {
    if !color_mana_cost {
        return (c4(), c1());
    }
    let bg = match rarity.to_ascii_uppercase().as_str() {
        "RARE" => rgba(0x35, 0x7e, 0xe3, 1.0),
        "EPIC" => rgba(0x6d, 0x3e, 0x92, 1.0),
        "LEGENDARY" => rgba(0xae, 0x70, 0x14, 1.0),
        _ => rgba(0xbf, 0xc1, 0xc4, 1.0),
    };
    (bg, c7())
}

/// Firestone `.color-class-cards` 奥秘助手职业右边线颜色
pub fn secret_class_color(class_id: &str) -> Option<D2D1_COLOR_F> {
    match class_id.to_ascii_uppercase().as_str() {
        "PALADIN" => Some(rgba(0xf1, 0xaf, 0x0d, 1.0)),
        "MAGE" => Some(rgba(0xdc, 0x10, 0xee, 1.0)),
        "HUNTER" => Some(rgba(0x05, 0xdd, 0x1a, 1.0)),
        "ROGUE" => Some(rgba(0x83, 0x05, 0xe7, 1.0)),
        _ => None,
    }
}

pub fn fill_rect(rt: &ID2D1RenderTarget, x: f32, y: f32, w: f32, h: f32, color: D2D1_COLOR_F) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    if let Some(b) = brush(rt, color) {
        unsafe {
            rt.FillRectangle(
                &D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                },
                &b,
            );
        }
    }
}

pub fn stroke_rect(
    rt: &ID2D1RenderTarget,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    stroke: f32,
    color: D2D1_COLOR_F,
) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    if let Some(b) = brush(rt, color) {
        let half = stroke * 0.5;
        unsafe {
            rt.DrawRectangle(
                &D2D_RECT_F {
                    left: x + half,
                    top: y + half,
                    right: x + w - half,
                    bottom: y + h - half,
                },
                &b,
                stroke,
                None,
            );
        }
    }
}

pub fn draw_line(rt: &ID2D1RenderTarget, a: (f32, f32), b: (f32, f32), width: f32, c: D2D1_COLOR_F) {
    if let Some(br) = brush(rt, c) {
        unsafe {
            rt.DrawLine(
                D2D_POINT_2F { x: a.0, y: a.1 },
                D2D_POINT_2F { x: b.0, y: b.1 },
                &br,
                width,
                None,
            );
        }
    }
}

pub fn fill_circle(rt: &ID2D1RenderTarget, cx: f32, cy: f32, r: f32, color: D2D1_COLOR_F) {
    if let Some(b) = brush(rt, color) {
        let e = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            rt.FillEllipse(&e, &b);
        }
    }
}

pub fn stroke_circle(rt: &ID2D1RenderTarget, cx: f32, cy: f32, r: f32, stroke: f32, color: D2D1_COLOR_F) {
    if let Some(b) = brush(rt, color) {
        let e = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            rt.DrawEllipse(&e, &b, stroke, None);
        }
    }
}

pub fn fill_radial_circle(
    rt: &ID2D1RenderTarget,
    cx: f32,
    cy: f32,
    r: f32,
    inner: D2D1_COLOR_F,
    outer: D2D1_COLOR_F,
) {
    let stops = [
        D2D1_GRADIENT_STOP {
            position: 0.0,
            color: inner,
        },
        D2D1_GRADIENT_STOP {
            position: 1.0,
            color: outer,
        },
    ];
    let brush_opt: Option<ID2D1RadialGradientBrush> = unsafe {
        let coll = rt
            .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            .ok();
        coll.and_then(|c| {
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: D2D_POINT_2F { x: cx, y: cy },
                gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
                radiusX: r,
                radiusY: r,
            };
            rt.CreateRadialGradientBrush(&props, None, &c).ok()
        })
    };
    if let Some(b) = brush_opt {
        let e = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            rt.FillEllipse(&e, &b);
        }
    } else {
        fill_circle(rt, cx, cy, r, outer);
    }
}

/// 使用 ID2D1BitmapBrush 将卡牌原画平滑抗锯齿裁剪到圆形内（无矩形背景溢色）
pub fn fill_bitmap_circle(
    rt: &ID2D1RenderTarget,
    bmp: &ID2D1Bitmap,
    cx: f32,
    cy: f32,
    r: f32,
    zoom: f32,
) {
    let size = unsafe { bmp.GetSize() };
    if size.width <= 0.0 || size.height <= 0.0 || r <= 0.0 {
        return;
    }
    let scale = ((r * 2.0) / size.width.min(size.height)) * zoom;
    let tx = cx - size.width * 0.5 * scale;
    let ty = cy - size.height * 0.5 * scale;
    let bb_props = D2D1_BITMAP_BRUSH_PROPERTIES {
        extendModeX: D2D1_EXTEND_MODE_CLAMP,
        extendModeY: D2D1_EXTEND_MODE_CLAMP,
        interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    };
    let br_props = D2D1_BRUSH_PROPERTIES {
        opacity: 1.0,
        transform: Matrix3x2 {
            M11: scale,
            M12: 0.0,
            M21: 0.0,
            M22: scale,
            M31: tx,
            M32: ty,
        },
    };
    if let Ok(bb) = unsafe { rt.CreateBitmapBrush(Some(bmp), Some(&bb_props), Some(&br_props)) } {
        let e = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            rt.FillEllipse(&e, &bb);
        }
    }
}

/// 8 方向 1px 描边文字（复刻 Firestone card-tile-background.scss 的 #181818 描边）
pub fn draw_text_outline(
    rt: &ID2D1RenderTarget,
    fmt: &IDWriteTextFormat,
    text: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: D2D1_COLOR_F,
    outline: D2D1_COLOR_F,
) {
    if text.is_empty() || w <= 2.0 || h <= 2.0 {
        return;
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    if let Some(ob) = brush(rt, outline) {
        const D: f32 = 0.85;
        for &(ox, oy) in &[
            (-D, -D),
            (0.0, -D),
            (D, -D),
            (-D, 0.0),
            (D, 0.0),
            (-D, D),
            (0.0, D),
            (D, D),
        ] {
            let rect = D2D_RECT_F {
                left: x + ox,
                top: y + oy,
                right: x + ox + w,
                bottom: y + oy + h,
            };
            unsafe {
                rt.DrawText(
                    &wide,
                    fmt,
                    &rect,
                    &ob,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
    }
    if let Some(fb) = brush(rt, color) {
        let rect = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        unsafe {
            rt.DrawText(
                &wide,
                fmt,
                &rect,
                &fb,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
}

/// 获取（并缓存）卡牌原画与其 16×4 模糊延展底图
pub fn get_tile_pair(
    rt: &ID2D1RenderTarget,
    tiles: &mut TileRenderer<'_>,
    card_id: &str,
) -> (Option<ID2D1Bitmap>, Option<ID2D1Bitmap>) {
    if card_id.is_empty() {
        return (None, None);
    }
    let blur_key = format!("__blur:{card_id}");
    if !tiles.bitmaps.contains_key(card_id) {
        let ready = tiles.on_tile_loaded.clone();
        if let Some(tile) = tiles.cache.get_or_fetch(card_id, move || ready()) {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            if let Ok(b) = unsafe {
                rt.CreateBitmap(
                    D2D_SIZE_U {
                        width: tile.width,
                        height: tile.height,
                    },
                    Some(tile.bgra.as_ptr().cast()),
                    tile.width * 4,
                    &props,
                )
            } {
                tiles.bitmaps.insert(card_id.to_string(), b);
            }
            if let Some(ref blur) = tile.blur_bgra {
                if let Ok(bb) = unsafe {
                    rt.CreateBitmap(
                        D2D_SIZE_U {
                            width: BLUR_W,
                            height: BLUR_H,
                        },
                        Some(blur.as_ptr().cast()),
                        BLUR_W * 4,
                        &props,
                    )
                } {
                    tiles.bitmaps.insert(blur_key.clone(), bb);
                }
            }
        }
    }
    (
        tiles.bitmaps.get(card_id).cloned(),
        tiles.bitmaps.get(&blur_key).cloned(),
    )
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CardBadges {
    pub count: i32,
    pub legendary: bool,
    pub created: bool,
    pub burned: bool,
    pub discarded: bool,
    pub transformed: bool,
    pub stolen: bool,
    pub countered: bool,
    pub graveyard: bool,
    pub top: bool,
    pub bottom: bool,
    pub dredged: bool,
    pub unknown_count: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DimKind {
    #[default]
    None,
    /// `其他`/`战场` 已使用区（Firestone opacity: 0.5，悬停 0.7）
    Used,
    /// 排除的奥秘/已用尽牌（Firestone dim-overlay #07081f 0.7）
    Dim,
    /// 缺失牌（Firestone .missing）
    Missing,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CardDrawOpts<'a> {
    pub color_mana_cost: bool,
    pub badges: CardBadges,
    pub dim: DimKind,
    /// 0 = 无, 1 = 源卡金框, 2 = 暖金关联蒙层, 3 = 青色关联蒙层
    pub highlight: u8,
    pub hovered: bool,
    pub show_prob: bool,
    /// -1 = 减费（绿），0 = 原费，+1 = 涨费（红）
    pub cost_delta: i8,
    /// 是否在卡名后附加身材变化（如 `(+2/+2)`）
    pub show_stats_change: bool,
    pub class_accent: Option<&'a str>,
    pub right_tag: Option<&'a str>,
}

/// 绘制 Firestone 标志性 `23×23` 双层冰蓝边框小方块
pub fn draw_double_box(rt: &ID2D1RenderTarget, x: f32, y: f32, border: D2D1_COLOR_F) {
    fill_rect(rt, x, y, BADGE_SIZE, BADGE_SIZE, rgb(BADGE_BG_HEX, 1.0));
    stroke_rect(rt, x, y, BADGE_SIZE, BADGE_SIZE, 1.0, border);
    stroke_rect(rt, x + 2.0, y + 2.0, BADGE_SIZE - 4.0, BADGE_SIZE - 4.0, 1.0, border);
}

#[derive(Clone, Copy)]
enum BadgeGlyph {
    Num(i32),
    Question,
    Legendary,
    Gift,
    Burned,
    Discarded,
    Transformed,
    Stolen,
    Countered,
    Graveyard,
    Top,
    Bottom,
}

fn draw_badge_glyph(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    g: BadgeGlyph,
    x: f32,
    y: f32,
    col: D2D1_COLOR_F,
) {
    let cx = x + BADGE_SIZE * 0.5;
    let cy = y + BADGE_SIZE * 0.5;
    match g {
        BadgeGlyph::Num(n) => {
            draw_text(rt, &res.font_badge_num, &n.to_string(), x, y - 0.5, BADGE_SIZE, BADGE_SIZE, col);
        }
        BadgeGlyph::Question => {
            draw_text(rt, &res.font_badge_num, "?", x, y - 0.5, BADGE_SIZE, BADGE_SIZE, col);
        }
        BadgeGlyph::Legendary => {
            // 简洁五角/菱形星标（对齐 card_legendary.svg）
            draw_line(rt, (cx, cy - 5.2), (cx, cy + 5.2), 1.5, col);
            draw_line(rt, (cx - 5.0, cy), (cx + 5.0, cy), 1.5, col);
            draw_line(rt, (cx - 3.3, cy - 3.3), (cx + 3.3, cy + 3.3), 1.2, col);
            draw_line(rt, (cx - 3.3, cy + 3.3), (cx + 3.3, cy - 3.3), 1.2, col);
            fill_circle(rt, cx, cy, 1.8, col);
        }
        BadgeGlyph::Gift => {
            // 衍生礼盒图标（对齐 card_gift.svg）
            stroke_rect(rt, cx - 4.8, cy - 1.8, 9.6, 6.2, 1.2, col);
            stroke_rect(rt, cx - 5.4, cy - 4.0, 10.8, 2.4, 1.1, col);
            draw_line(rt, (cx, cy - 4.0), (cx, cy + 4.4), 1.15, col);
            draw_line(rt, (cx - 2.6, cy - 5.8), (cx, cy - 4.0), 1.1, col);
            draw_line(rt, (cx + 2.6, cy - 5.8), (cx, cy - 4.0), 1.1, col);
        }
        BadgeGlyph::Burned => {
            // 爆牌火焰（对齐 card_burned.svg）
            draw_line(rt, (cx, cy - 5.5), (cx + 3.8, cy + 0.5), 1.35, col);
            draw_line(rt, (cx + 3.8, cy + 0.5), (cx + 2.0, cy + 5.0), 1.35, col);
            draw_line(rt, (cx + 2.0, cy + 5.0), (cx - 2.0, cy + 5.0), 1.35, col);
            draw_line(rt, (cx - 2.0, cy + 5.0), (cx - 3.8, cy + 0.5), 1.35, col);
            draw_line(rt, (cx - 3.8, cy + 0.5), (cx, cy - 5.5), 1.35, col);
            draw_line(rt, (cx, cy - 1.2), (cx, cy + 3.2), 1.2, col);
        }
        BadgeGlyph::Discarded => {
            // 弃牌（斜杠卡片）
            stroke_rect(rt, cx - 4.0, cy - 5.2, 8.0, 10.4, 1.2, col);
            draw_line(rt, (cx - 5.2, cy + 4.2), (cx + 5.2, cy - 4.2), 1.3, col);
        }
        BadgeGlyph::Transformed => {
            // 变形（双向循环箭头）
            draw_line(rt, (cx - 4.5, cy - 2.2), (cx + 4.5, cy - 2.2), 1.25, col);
            draw_line(rt, (cx + 2.0, cy - 4.6), (cx + 4.5, cy - 2.2), 1.25, col);
            draw_line(rt, (cx + 4.5, cy + 2.2), (cx - 4.5, cy + 2.2), 1.25, col);
            draw_line(rt, (cx - 2.0, cy + 4.6), (cx - 4.5, cy + 2.2), 1.25, col);
        }
        BadgeGlyph::Stolen => {
            // 偷取（面罩眼罩图标，对齐 card_stolen.svg）
            fill_round_rect(rt, cx - 5.8, cy - 2.8, 11.6, 5.6, 2.6, col);
            fill_circle(rt, cx - 2.4, cy, 1.4, rgb(BADGE_BG_HEX, 1.0));
            fill_circle(rt, cx + 2.4, cy, 1.4, rgb(BADGE_BG_HEX, 1.0));
        }
        BadgeGlyph::Countered => {
            // 被反制（禁止圆斜杠）
            stroke_circle(rt, cx, cy, 5.0, 1.35, rgba(0xff, 0x6b, 0x6b, 1.0));
            draw_line(rt, (cx - 3.6, cy + 3.6), (cx + 3.6, cy - 3.6), 1.35, rgba(0xff, 0x6b, 0x6b, 1.0));
        }
        BadgeGlyph::Graveyard => {
            // 墓碑（对齐 card_graveyard.svg）
            fill_round_rect(rt, cx - 3.8, cy - 5.0, 7.6, 8.2, 3.6, col);
            fill_rect(rt, cx - 5.0, cy + 3.2, 10.0, 1.8, col);
            draw_line(rt, (cx, cy - 3.2), (cx, cy + 1.0), 1.1, rgb(BADGE_BG_HEX, 1.0));
            draw_line(rt, (cx - 1.9, cy - 1.3), (cx + 1.9, cy - 1.3), 1.1, rgb(BADGE_BG_HEX, 1.0));
        }
        BadgeGlyph::Top => {
            // 向上箭头（库顶/探底置顶）
            draw_line(rt, (cx, cy - 4.8), (cx, cy + 4.8), 1.35, col);
            draw_line(rt, (cx - 3.8, cy - 1.0), (cx, cy - 4.8), 1.35, col);
            draw_line(rt, (cx + 3.8, cy - 1.0), (cx, cy - 4.8), 1.35, col);
        }
        BadgeGlyph::Bottom => {
            // 向下箭头（库底）
            draw_line(rt, (cx, cy - 4.8), (cx, cy + 4.8), 1.35, col);
            draw_line(rt, (cx - 3.8, cy + 1.0), (cx, cy + 4.8), 1.35, col);
            draw_line(rt, (cx + 3.8, cy + 1.0), (cx, cy + 4.8), 1.35, col);
        }
    }
}

/// 绘制 1:1 Firestone `deck-card` 卡牌行（固定 26 DIP 高）
pub fn draw_firestone_card(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    tiles: &mut TileRenderer<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    card: &DeckCardView,
    opts: CardDrawOpts<'_>,
) {
    let prob_w = if opts.show_prob { 34.0 } else { 0.0 };
    let tag_w = opts
        .right_tag
        .filter(|s| !s.is_empty())
        .map_or(0.0, |s| (s.chars().count() as f32 * 7.5 + 8.0).max(28.0));
    let end = x + w - prob_w - tag_w;
    let body_w = (end - x).max(MANA_W + 20.0);

    // 1. 基础底色 #101530
    fill_rect(rt, x, y, w, h, c7());
    fill_rect(rt, x, y, body_w, h, c6());

    // 2. 卡图 + 左侧模糊延展底图（useNewCardTileStyle，使用 PushLayer 透明度蒙版无缝融合，零竖缝）
    let art_id = if !card.art_override.is_empty() {
        card.art_override.as_str()
    } else {
        card.card_id.as_str()
    };
    let (bmp_opt, blur_opt) = get_tile_pair(rt, tiles, art_id);
    if let Some(ref blur) = blur_opt {
        let dst = D2D_RECT_F {
            left: x + MANA_W,
            top: y,
            right: end,
            bottom: y + h,
        };
        unsafe {
            rt.DrawBitmap(
                blur,
                Some(&dst),
                0.88,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
    }
    let art_w = (h * 4.7).min((body_w - MANA_W).max(40.0) * 0.72);
    let art_x = end - art_w;
    if let Some(ref bmp) = bmp_opt {
        let size = unsafe { bmp.GetSize() };
        if size.width > 0.0 && size.height > 0.0 {
            let ratio = (art_w / size.width).max(h / size.height);
            let dx = ((size.width - art_w / ratio) * 0.5).max(0.0);
            let dy = ((size.height - h / ratio) * 0.5).max(0.0);
            let src = D2D_RECT_F {
                left: dx,
                top: dy,
                right: size.width - dx,
                bottom: size.height - dy,
            };
            let dst = D2D_RECT_F {
                left: art_x,
                top: y,
                right: end,
                bottom: y + h,
            };
            // 复刻 CSS mask-image: linear-gradient(to right, rgba(0,0,0,0) 0%, rgba(0,0,0,0) 15%, black 42%, black 100%)
            let mask_brush: Option<ID2D1Brush> = linear_brush(
                rt,
                art_x + art_w * 0.08,
                y,
                art_x + art_w * 0.44,
                y,
                rgba(0, 0, 0, 0.0),
                rgba(0, 0, 0, 1.0),
            )
            .and_then(|lb| lb.cast().ok());
            if let (Some(mask), Ok(layer)) = (mask_brush, unsafe { rt.CreateLayer(None) }) {
                let params = D2D1_LAYER_PARAMETERS {
                    contentBounds: dst,
                    geometricMask: std::mem::ManuallyDrop::new(None),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity: 1.0,
                    opacityBrush: std::mem::ManuallyDrop::new(Some(mask.clone())),
                    layerOptions: D2D1_LAYER_OPTIONS_NONE,
                };
                unsafe {
                    rt.PushLayer(&params, &layer);
                    rt.DrawBitmap(
                        bmp,
                        Some(&dst),
                        1.0,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        Some(&src),
                    );
                    // card-image-overlay 放入 Layer 内随蒙版平滑渐入，彻底杜绝 art_x 处明暗跳变
                    fill_rect(rt, art_x, y, art_w, h, rgba(0, 0, 0, 0.18));
                    rt.PopLayer();
                    // 释放 ManuallyDrop 持有的额外 COM 引用
                    let mut p = params;
                    std::mem::ManuallyDrop::drop(&mut p.opacityBrush);
                }
            } else {
                unsafe {
                    rt.DrawBitmap(
                        bmp,
                        Some(&dst),
                        1.0,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        Some(&src),
                    );
                }
                fill_grad_round_rect(
                    rt,
                    art_x - 1.0,
                    y,
                    art_w * 0.44 + 1.0,
                    h,
                    0.0,
                    rgb(C6, 0.94),
                    rgb(C6, 0.0),
                    true,
                );
                fill_rect(rt, art_x, y, art_w, h, rgba(0, 0, 0, 0.18));
            }
        }
    }

    // 3. 左侧 30×26 法力水晶块（-2 表示无费用附加效果；支持减费绿/涨费红指示）
    let (mana_bg, mut mana_fg) = if card.cost == -2 {
        (c4(), c1())
    } else {
        mana_colors(&card.rarity, opts.color_mana_cost)
    };
    fill_rect(rt, x, y, MANA_W, h, mana_bg);
    if opts.cost_delta != 0 && card.cost >= 0 {
        let delta_col = if opts.cost_delta < 0 {
            rgb(WIN_GREEN, 1.0)
        } else {
            rgba(0xff, 0x52, 0x52, 1.0)
        };
        // 底部 2.5px 费用变化色条 + 浅色背景时压暗文字保证可读
        fill_rect(rt, x, y + h - 2.5, MANA_W, 2.5, delta_col);
        if !opts.color_mana_cost {
            mana_fg = delta_col;
        }
    }
    let cost_str = if card.cost == -2 {
        String::new()
    } else if card.cost < 0 {
        "?".to_string()
    } else {
        card.cost.to_string()
    };
    draw_text(rt, &res.font_mana, &cost_str, x, y - 0.5, MANA_W, h, mana_fg);

    // 4. 右侧 23×23 双框小方块徽章（从右向左排列，对齐 deck-card.component.ts）
    let mut glyphs = Vec::with_capacity(4);
    if opts.badges.unknown_count {
        glyphs.push(BadgeGlyph::Question);
    } else if opts.badges.count > 1 {
        glyphs.push(BadgeGlyph::Num(opts.badges.count));
    }
    if opts.badges.graveyard {
        glyphs.push(BadgeGlyph::Graveyard);
    }
    if opts.badges.discarded {
        glyphs.push(BadgeGlyph::Discarded);
    }
    if opts.badges.legendary {
        glyphs.push(BadgeGlyph::Legendary);
    }
    if opts.badges.top || opts.badges.dredged {
        glyphs.push(BadgeGlyph::Top);
    } else if opts.badges.bottom {
        glyphs.push(BadgeGlyph::Bottom);
    }
    if opts.badges.countered {
        glyphs.push(BadgeGlyph::Countered);
    }
    if opts.badges.stolen {
        glyphs.push(BadgeGlyph::Stolen);
    }
    if opts.badges.created {
        glyphs.push(BadgeGlyph::Gift);
    }
    if opts.badges.transformed {
        glyphs.push(BadgeGlyph::Transformed);
    }
    if opts.badges.burned {
        glyphs.push(BadgeGlyph::Burned);
    }
    // 最多显示 3 枚以保证卡名可读
    glyphs.truncate(3);
    let mut right_edge = end;
    let by = y + (h - BADGE_SIZE) * 0.5;
    for g in glyphs {
        right_edge -= BADGE_SIZE + 1.0;
        draw_double_box(rt, right_edge, by, c1());
        draw_badge_glyph(rt, res, g, right_edge, by, c1());
    }

    // 5. 卡名（#ffe3ba + 1px #181818 8 向描边，可选附加身材变化 `(+A/+H)`）
    let name_x = x + MANA_W + 8.0;
    let name_w = (right_edge - name_x - 3.0).max(20.0);
    let full_name = if opts.show_stats_change && !card.stat_delta.is_empty() {
        format!("{} {}", card.name, card.stat_delta)
    } else {
        card.name.clone()
    };
    let max_chars = ((name_w / 12.6).floor() as usize).max(2);
    let label = decks::shorten(&full_name, max_chars);
    let name_color = if opts.dim == DimKind::Missing {
        c1()
    } else {
        rgb(CARD_NAME_HEX, 1.0)
    };
    draw_text_outline(
        rt,
        &res.font_card_fs,
        &label,
        name_x,
        y - 0.5,
        name_w,
        h,
        name_color,
        rgb(OUTLINE_HEX, 0.96),
    );

    // 6. 奥秘助手职业边框（.color-class-cards）
    if let Some(cls) = opts.class_accent.and_then(secret_class_color) {
        fill_rect(rt, end - 2.0, y, 2.0, h, cls);
        fill_grad_round_rect(rt, x + MANA_W, y, end - x - MANA_W, 1.5, 0.0, D2D1_COLOR_F { a: 0.0, ..cls }, cls, true);
        fill_grad_round_rect(rt, x + MANA_W, y + h - 1.5, end - x - MANA_W, 1.5, 0.0, D2D1_COLOR_F { a: 0.0, ..cls }, cls, true);
    }

    // 7. 战场可选右侧短标签（攻防/持久）
    if tag_w > 0.0 {
        if let Some(tag) = opts.right_tag {
            fill_rect(rt, end, y, tag_w, h, c5());
            stroke_rect(rt, end, y, tag_w, h, 1.0, c3());
            draw_text(rt, &res.font_tiny_center, tag, end, y, tag_w, h, c1());
        }
    }

    // 8. 可选单抽概率列（默认关闭）
    if opts.show_prob {
        let px = x + w - prob_w;
        fill_rect(rt, px, y, prob_w, h, c7());
        let txt = if card.draw_prob_pct > 0.0 && card.draw_prob_pct < 1.0 {
            "<1%".to_string()
        } else if card.draw_prob_pct > 99.0 && card.draw_prob_pct < 100.0 {
            ">99%".to_string()
        } else {
            format!("{:.0}%", card.draw_prob_pct)
        };
        let col = if card.draw_prob_pct >= 99.9 {
            gold()
        } else if card.draw_prob_pct <= 0.0 {
            c3()
        } else {
            c1()
        };
        draw_text(rt, &res.font_right_fs, &txt, px, y, prob_w - 3.0, h, col);
    }

    // 9. 变暗蒙层（dim-overlay / darken-used-cards）
    match opts.dim {
        DimKind::None => {}
        DimKind::Used => {
            let alpha = if opts.hovered { 0.30 } else { 0.50 };
            fill_rect(rt, x, y, body_w, h, rgb(C7, alpha));
        }
        DimKind::Dim => {
            fill_rect(rt, x, y, body_w, h, rgb(C7, 0.70));
        }
        DimKind::Missing => {
            fill_grad_round_rect(
                rt,
                x + MANA_W,
                y,
                body_w - MANA_W,
                h,
                0.0,
                rgb(C4, 0.90),
                rgb(C4, 0.45),
                true,
            );
            stroke_rect(rt, x, y, body_w, h, 2.0, c1());
        }
    }

    // 10. 关联高亮（--card-highlight-color-1 / -2）
    match opts.highlight {
        1 => {
            fill_rect(rt, x, y, body_w, h, rgb(GOLD_HEX, 0.22));
            stroke_rect(rt, x, y, body_w, h, 1.5, gold());
        }
        2 => {
            fill_rect(rt, x, y, body_w, h, rgb(GOLD_HEX, 0.40));
        }
        3 => {
            fill_rect(rt, x, y, body_w, h, rgba(0x48, 0xff, 0xe7, 0.40));
        }
        _ => {}
    }

    // 11. 悬停高亮细框
    if opts.hovered {
        fill_rect(rt, x, y, body_w, h, rgb(C1, 0.08));
        stroke_rect(rt, x, y, body_w, h, 1.0, rgb(C1, 0.85));
    }
}

/// 绘制矢量手牌图标（复刻 cards_in_hand.svg，居中于 cx, cy）
pub fn draw_hand_icon(rt: &ID2D1RenderTarget, cx: f32, cy: f32, col: D2D1_COLOR_F) {
    stroke_rect(rt, cx - 7.5, cy - 4.0, 6.2, 9.2, 1.25, col);
    fill_rect(rt, cx - 3.6, cy - 6.0, 7.2, 10.8, c5());
    stroke_rect(rt, cx - 3.6, cy - 6.0, 7.2, 10.8, 1.3, col);
    fill_rect(rt, cx + 1.2, cy - 4.0, 6.2, 9.2, c5());
    stroke_rect(rt, cx + 1.2, cy - 4.0, 6.2, 9.2, 1.25, col);
}

/// 绘制矢量牌库堆叠图标（复刻 cards_in_deck.svg，居中于 cx, cy）
pub fn draw_deck_icon(rt: &ID2D1RenderTarget, cx: f32, cy: f32, col: D2D1_COLOR_F) {
    stroke_rect(rt, cx - 5.5, cy - 6.5, 9.2, 11.0, 1.25, col);
    draw_line(rt, (cx - 3.2, cy + 6.5), (cx + 5.7, cy + 6.5), 1.3, col);
    draw_line(rt, (cx + 5.7, cy + 6.5), (cx + 5.7, cy - 4.0), 1.3, col);
    draw_line(rt, (cx - 2.5, cy - 2.5), (cx + 0.8, cy - 2.5), 1.1, col);
    draw_line(rt, (cx - 2.5, cy + 0.5), (cx + 0.8, cy + 0.5), 1.1, col);
}

/// 绘制复制图标（两个错位小方框）或成功对勾
pub fn draw_copy_icon(rt: &ID2D1RenderTarget, cx: f32, cy: f32, ok: bool, col: D2D1_COLOR_F) {
    if ok {
        let g = rgb(WIN_GREEN, 1.0);
        draw_line(rt, (cx - 4.2, cy + 0.4), (cx - 1.2, cy + 3.6), 1.6, g);
        draw_line(rt, (cx - 1.2, cy + 3.6), (cx + 4.5, cy - 3.2), 1.6, g);
    } else {
        stroke_rect(rt, cx - 4.8, cy - 2.5, 6.8, 7.8, 1.15, col);
        draw_line(rt, (cx - 2.2, cy - 4.8), (cx + 4.4, cy - 4.8), 1.15, col);
        draw_line(rt, (cx + 4.4, cy - 4.8), (cx + 4.4, cy + 2.6), 1.15, col);
    }
}

/// 绘制导入图标（向下入盒箭头）
pub fn draw_import_icon(rt: &ID2D1RenderTarget, cx: f32, cy: f32, col: D2D1_COLOR_F) {
    draw_line(rt, (cx, cy - 5.0), (cx, cy + 2.0), 1.25, col);
    draw_line(rt, (cx - 2.8, cy - 0.6), (cx, cy + 2.2), 1.25, col);
    draw_line(rt, (cx + 2.8, cy - 0.6), (cx, cy + 2.2), 1.25, col);
    draw_line(rt, (cx - 4.6, cy + 1.8), (cx - 4.6, cy + 4.6), 1.2, col);
    draw_line(rt, (cx - 4.6, cy + 4.6), (cx + 4.6, cy + 4.6), 1.2, col);
    draw_line(rt, (cx + 4.6, cy + 4.6), (cx + 4.6, cy + 1.8), 1.2, col);
}

/// 绘制控制栏齿轮（设置）图标
pub fn draw_gear_icon(rt: &ID2D1RenderTarget, cx: f32, cy: f32, col: D2D1_COLOR_F) {
    stroke_circle(rt, cx, cy, 4.0, 1.4, col);
    fill_circle(rt, cx, cy, 1.4, col);
    for i in 0..8 {
        let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
        let (s, c) = ang.sin_cos();
        draw_line(rt, (cx + c * 4.4, cy + s * 4.4), (cx + c * 6.2, cy + s * 6.2), 1.35, col);
    }
}

/// 绘制最小化后的 Firestone 风格圆形悬浮图标（56×56）
pub fn draw_minimized_widget(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    w: f32,
    h: f32,
    left: bool,
    count: i32,
    hovered: bool,
) {
    let cx = w * 0.5;
    let cy = h * 0.5;
    let r = (w.min(h) * 0.5) - 2.0;
    fill_radial_circle(
        rt,
        cx,
        cy,
        r,
        if hovered { rgba(0x46, 0x35, 0xa8, 1.0) } else { rgba(0x30, 0x23, 0x80, 1.0) },
        rgba(0x18, 0x18, 0x2b, 1.0),
    );
    let ring = if hovered { gold() } else { c1() };
    stroke_circle(rt, cx, cy, r - 0.5, 2.4, ring);
    stroke_circle(rt, cx, cy, r - 4.5, 0.9, rgb(C1, 0.45));
    if left {
        // 对手：简约眼睛图标
        for sy in [-1.0, 1.0] {
            draw_line(rt, (cx - 11.0, cy - 3.0), (cx - 4.0, cy - 3.0 + sy * 6.0), 1.6, ring);
            draw_line(rt, (cx - 4.0, cy - 3.0 + sy * 6.0), (cx + 4.0, cy - 3.0 + sy * 6.0), 1.6, ring);
            draw_line(rt, (cx + 4.0, cy - 3.0 + sy * 6.0), (cx + 11.0, cy - 3.0), 1.6, ring);
        }
        fill_circle(rt, cx, cy - 3.0, 3.2, gold());
    } else {
        draw_deck_icon(rt, cx, cy - 4.0, ring);
    }
    draw_text(
        rt,
        &res.font_tiny_center,
        &count.to_string(),
        cx - 16.0,
        cy + 7.5,
        32.0,
        14.0,
        ring,
    );
}

pub const SECRETS_MIN_SIZE: f32 = 48.0;

/// 绘制奥秘助手最小化后的圆形 `?` 悬浮徽标（48×48）
pub fn draw_secrets_minimized_widget(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    w: f32,
    h: f32,
    secret_count: usize,
    hovered: bool,
) {
    let cx = w * 0.5;
    let cy = h * 0.5;
    let r = (w.min(h) * 0.5) - 2.0;
    fill_radial_circle(
        rt,
        cx,
        cy,
        r,
        if hovered { rgba(0x6d, 0x3e, 0x92, 1.0) } else { rgba(0x3a, 0x20, 0x66, 1.0) },
        rgba(0x18, 0x10, 0x2b, 1.0),
    );
    let ring = if hovered { gold() } else { c1() };
    stroke_circle(rt, cx, cy, r - 0.5, 2.2, ring);
    draw_text(rt, &res.font_mana, "?", cx - 14.0, cy - 13.0, 28.0, 22.0, gold());
    draw_text(
        rt,
        &res.font_tiny_center,
        &secret_count.to_string(),
        cx - 14.0,
        cy + 5.5,
        28.0,
        13.0,
        ring,
    );
}
