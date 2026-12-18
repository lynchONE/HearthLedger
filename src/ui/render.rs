use crate::ai::AiAdvice;
use crate::carddb::tiles::TileCache;
use crate::gamestate::{DeckCardView, GameMode, GameSnapshot};
use std::collections::HashMap;
use std::sync::Arc;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_POINT_2F,
    D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1LinearGradientBrush,
    ID2D1RenderTarget, ID2D1SolidColorBrush, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_PRESENT_OPTIONS_NONE,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

/// 共享 Direct2D / DirectWrite 矢量渲染与炉石酒馆风格微软雅黑字体资源
pub struct D2dResources {
    pub d2d_factory: ID2D1Factory,
    pub _dwrite_factory: IDWriteFactory,
    pub font_title: IDWriteTextFormat,
    pub font_section: IDWriteTextFormat,
    pub font_card: IDWriteTextFormat,
    pub font_body: IDWriteTextFormat,
    pub font_body_wrap: IDWriteTextFormat,
    pub font_small: IDWriteTextFormat,
    pub font_small_wrap: IDWriteTextFormat,
    pub font_center_bold: IDWriteTextFormat,
    pub font_right: IDWriteTextFormat,
    // Firestone 记牌器专用字号
    pub font_mana: IDWriteTextFormat,
    pub font_card_fs: IDWriteTextFormat,
    pub font_title_fs: IDWriteTextFormat,
    pub font_zone: IDWriteTextFormat,
    pub font_zone_left: IDWriteTextFormat,
    pub font_badge_num: IDWriteTextFormat,
    pub font_wordmark: IDWriteTextFormat,
    pub font_right_fs: IDWriteTextFormat,
    pub font_tiny_center: IDWriteTextFormat,
}

/// 单个悬浮窗持有的 GPU 卡牌原画位图缓存与异步触发器
pub mod decks;
mod impact;
pub mod theme;
pub mod widgets;
pub struct TileRenderer<'a> {
    pub bitmaps: &'a mut HashMap<String, ID2D1Bitmap>,
    pub cache: &'a Arc<TileCache>,
    pub hits: &'a mut Vec<CardHit>,
    pub panel: &'a mut decks::Panel,
    pub on_tile_loaded: Arc<dyn Fn() + Send + Sync>,
}

pub struct CardHit {
    pub rect: D2D_RECT_F,
    pub id: String,
}

impl D2dResources {
    pub fn new() -> Result<Self, String> {
        unsafe {
            let d2d_factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                .map_err(|e| format!("初始化 Direct2D 工厂失败: {}", e))?;

            let dwrite_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("初始化 DirectWrite 字体引擎失败: {}", e))?;

            let make_fmt_family =
                |family: PCWSTR, size: f32, weight, align, valign, wrap| -> Result<IDWriteTextFormat, String> {
                    let fmt = dwrite_factory
                        .CreateTextFormat(
                            family,
                            None,
                            weight,
                            DWRITE_FONT_STYLE_NORMAL,
                            DWRITE_FONT_STRETCH_NORMAL,
                            size,
                            w!("zh-CN"),
                        )
                        .map_err(|e| format!("创建字体格式失败: {}", e))?;
                    let _ = fmt.SetTextAlignment(align);
                    let _ = fmt.SetParagraphAlignment(valign);
                    let _ = fmt.SetWordWrapping(wrap);
                    Ok(fmt)
                };
            let make_fmt = |size: f32, weight, align, valign, wrap| {
                make_fmt_family(w!("Microsoft YaHei UI"), size, weight, align, valign, wrap)
            };
            // 对齐 Firestone 数字衬线风格（Passion One / Belwe 风格近似）：英文与数字使用 Georgia，中文自动回退微软雅黑
            let make_num_fmt = |size: f32, weight, align, valign, wrap| {
                make_fmt_family(w!("Georgia"), size, weight, align, valign, wrap)
            };

            Ok(Self {
                d2d_factory,
                font_title: make_fmt(
                    15.0,
                    DWRITE_FONT_WEIGHT_BOLD,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    DWRITE_WORD_WRAPPING_NO_WRAP,
                )?,
                font_section: make_fmt(
                    12.5,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    DWRITE_WORD_WRAPPING_NO_WRAP,
                )?,
                font_card: make_fmt(
                    13.8,
                    DWRITE_FONT_WEIGHT_BOLD,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    DWRITE_WORD_WRAPPING_NO_WRAP,
                )?,
                font_body: make_fmt(
                    13.2,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    DWRITE_WORD_WRAPPING_NO_WRAP,
                )?,
                font_body_wrap: make_fmt(
                    13.2,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                    DWRITE_WORD_WRAPPING_WRAP,
                )?,
                font_small: make_fmt(
                    11.8,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    DWRITE_WORD_WRAPPING_NO_WRAP,
                )?,
                font_small_wrap: make_fmt(
                    12.0,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                    DWRITE_WORD_WRAPPING_WRAP,
                )?,
                font_center_bold: make_fmt(
                    13.0,
                    DWRITE_FONT_WEIGHT_BOLD,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    DWRITE_WORD_WRAPPING_NO_WRAP,
                )?,
                font_right: make_fmt(
                    12.2,
                    DWRITE_FONT_WEIGHT_BOLD,
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    DWRITE_WORD_WRAPPING_NO_WRAP,
                )?,
                font_mana: make_num_fmt(
                    15.5,
                    DWRITE_FONT_WEIGHT_BOLD,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    DWRITE_WORD_WRAPPING_NO_WRAP,
                )?,
                font_card_fs: make_fmt(
                    12.6,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    DWRITE_WORD_WRAPPING_NO_WRAP,
                )?,
                font_title_fs: make_fmt(
                    13.2,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    DWRITE_WORD_WRAPPING_NO_WRAP,
                )?,
                font_zone: make_fmt(
                    13.6,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    DWRITE_WORD_WRAPPING_NO_WRAP,
                )?,
                font_zone_left: make_fmt(
                    12.5,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    DWRITE_WORD_WRAPPING_NO_WRAP,
                )?,
                font_badge_num: make_num_fmt(
                    13.0,
                    DWRITE_FONT_WEIGHT_BOLD,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    DWRITE_WORD_WRAPPING_NO_WRAP,
                )?,
                font_wordmark: make_fmt(
                    10.5,
                    DWRITE_FONT_WEIGHT_BOLD,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    DWRITE_WORD_WRAPPING_NO_WRAP,
                )?,
                font_right_fs: make_fmt(
                    11.2,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    DWRITE_WORD_WRAPPING_NO_WRAP,
                )?,
                font_tiny_center: make_num_fmt(
                    10.5,
                    DWRITE_FONT_WEIGHT_BOLD,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    DWRITE_WORD_WRAPPING_NO_WRAP,
                )?,
                _dwrite_factory: dwrite_factory,
            })
        }
    }

    pub fn create_target(&self, hwnd: HWND, scale: f32) -> Result<ID2D1HwndRenderTarget, String> {
        unsafe {
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let w = (rc.right - rc.left).max(1) as u32;
            let h = (rc.bottom - rc.top).max(1) as u32;
            let dpi = 96.0 * scale.clamp(0.85, 2.8);

            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi,
                dpiY: dpi,
                ..Default::default()
            };
            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U { width: w, height: h },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            let rt = self
                .d2d_factory
                .CreateHwndRenderTarget(&rt_props, &hwnd_props)
                .map_err(|e| format!("创建窗口 Direct2D 渲染目标失败: {}", e))?;
            rt.SetDpi(dpi, dpi);
            Ok(rt)
        }
    }
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (r as f32) / 255.0,
        g: (g as f32) / 255.0,
        b: (b as f32) / 255.0,
        a,
    }
}

/// 炉石各职业标志性旗帜主色（使用客户端职业配色）
#[allow(dead_code)]
fn class_banner_colors(class_id: &str) -> (D2D1_COLOR_F, D2D1_COLOR_F) {
    match class_id.to_uppercase().as_str() {
        "HUNTER" => (rgba(32, 78, 44, 1.0), rgba(18, 42, 26, 1.0)),
        "MAGE" => (rgba(28, 66, 118, 1.0), rgba(18, 36, 68, 1.0)),
        "WARRIOR" => (rgba(104, 34, 32, 1.0), rgba(56, 20, 20, 1.0)),
        "PALADIN" => (rgba(116, 84, 24, 1.0), rgba(62, 42, 14, 1.0)),
        "PRIEST" => (rgba(74, 54, 96, 1.0), rgba(40, 28, 54, 1.0)),
        "ROGUE" => (rgba(56, 48, 40, 1.0), rgba(30, 25, 22, 1.0)),
        "SHAMAN" => (rgba(24, 62, 102, 1.0), rgba(16, 36, 60, 1.0)),
        "WARLOCK" => (rgba(76, 30, 88, 1.0), rgba(40, 16, 48, 1.0)),
        "DRUID" => (rgba(88, 54, 24, 1.0), rgba(48, 28, 14, 1.0)),
        "DEMONHUNTER" => (rgba(22, 82, 62, 1.0), rgba(14, 44, 34, 1.0)),
        "DEATHKNIGHT" => (rgba(30, 62, 88, 1.0), rgba(18, 34, 50, 1.0)),
        _ => (rgba(62, 40, 32, 1.0), rgba(36, 23, 20, 1.0)), // 暖酒馆深木金默认头图
    }
}

fn brush(rt: &ID2D1RenderTarget, color: D2D1_COLOR_F) -> Option<ID2D1SolidColorBrush> {
    unsafe { rt.CreateSolidColorBrush(&color, None).ok() }
}

fn linear_brush(
    rt: &ID2D1RenderTarget,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    c1: D2D1_COLOR_F,
    c2: D2D1_COLOR_F,
) -> Option<ID2D1LinearGradientBrush> {
    unsafe {
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: c1,
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: c2,
            },
        ];
        let coll = rt
            .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            .ok()?;
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: D2D_POINT_2F { x: x1, y: y1 },
            endPoint: D2D_POINT_2F { x: x2, y: y2 },
        };
        rt.CreateLinearGradientBrush(&props, None, &coll).ok()
    }
}

fn fill_round_rect(rt: &ID2D1RenderTarget, x: f32, y: f32, w: f32, h: f32, radius: f32, color: D2D1_COLOR_F) {
    if let Some(b) = brush(rt, color) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            rt.FillRoundedRectangle(&rr, &b);
        }
    }
}

fn fill_grad_round_rect(
    rt: &ID2D1RenderTarget,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    c1: D2D1_COLOR_F,
    c2: D2D1_COLOR_F,
    horizontal: bool,
) {
    let lb = if horizontal {
        linear_brush(rt, x, y, x + w, y, c1, c2)
    } else {
        linear_brush(rt, x, y, x, y + h, c1, c2)
    };
    if let Some(b) = lb {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            rt.FillRoundedRectangle(&rr, &b);
        }
    }
}

fn stroke_round_rect(
    rt: &ID2D1RenderTarget,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    stroke: f32,
    color: D2D1_COLOR_F,
) {
    if let Some(b) = brush(rt, color) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            rt.DrawRoundedRectangle(&rr, &b, stroke, None);
        }
    }
}

#[allow(dead_code)]
fn draw_gold_divider(rt: &ID2D1RenderTarget, x1: f32, y: f32, x2: f32) {
    if let Some(b) = linear_brush(
        rt,
        x1,
        y,
        x2,
        y,
        rgba(235, 192, 102, 0.9),
        rgba(148, 102, 38, 0.25),
    ) {
        unsafe {
            rt.DrawLine(
                D2D_POINT_2F { x: x1, y },
                D2D_POINT_2F { x: x2, y },
                &b,
                1.4,
                None,
            );
        }
    }
}

fn draw_text(
    rt: &ID2D1RenderTarget,
    fmt: &IDWriteTextFormat,
    text: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: D2D1_COLOR_F,
) {
    if text.is_empty() || w <= 2.0 || h <= 2.0 {
        return;
    }
    let Some(b) = brush(rt, color) else { return };
    let wide: Vec<u16> = text.encode_utf16().collect();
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
            &b,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

/// 带微弱暗色文字阴影的文本绘制（在真实卡牌原画上方清晰度极佳）
fn draw_text_shadow(
    rt: &ID2D1RenderTarget,
    fmt: &IDWriteTextFormat,
    text: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: D2D1_COLOR_F,
) {
    draw_text(rt, fmt, text, x + 1.0, y + 1.0, w, h, rgba(8, 5, 4, 0.92));
    draw_text(rt, fmt, text, x, y, w, h, color);
}

#[allow(dead_code)]
fn rarity_color(rarity: &str) -> D2D1_COLOR_F {
    match rarity.to_uppercase().as_str() {
        "LEGENDARY" => rgba(251, 168, 28, 1.0), // 传说橙金
        "EPIC" => rgba(196, 122, 255, 1.0),     // 史诗紫晶
        "RARE" => rgba(64, 168, 255, 1.0),      // 稀有蓝晶
        _ => rgba(214, 196, 165, 0.85),         // 普通羊皮纸白
    }
}

/// 获取或创建当前 RenderTarget 的卡牌原画 GPU 位图
fn get_card_tile_bitmap<'a>(
    rt: &ID2D1RenderTarget,
    tiles: &'a mut TileRenderer<'_>,
    card_id: &str,
) -> Option<&'a ID2D1Bitmap> {
    if card_id.is_empty() {
        return None;
    }
    if !tiles.bitmaps.contains_key(card_id) {
        let ready = tiles.on_tile_loaded.clone();
        let decoded = tiles.cache.get_or_fetch(card_id, move || ready());
        if let Some(tile) = decoded {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let bmp = unsafe {
                rt.CreateBitmap(
                    D2D_SIZE_U {
                        width: tile.width,
                        height: tile.height,
                    },
                    Some(tile.bgra.as_ptr() as *const _),
                    tile.width * 4,
                    &props,
                )
                .ok()
            };
            if let Some(b) = bmp {
                tiles.bitmaps.insert(card_id.to_string(), b);
            }
        }
    }
    tiles.bitmaps.get(card_id)
}

/// 炉石酒馆双层古铜烫金底板 + 职业旗帜顶栏 + 右上角原生可点击 `×` 关闭按钮
#[allow(dead_code)]
fn draw_tavern_chrome(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    width: f32,
    height: f32,
    header_h: f32,
    hc1: D2D1_COLOR_F,
    hc2: D2D1_COLOR_F,
    border_col: D2D1_COLOR_F,
) {
    // 暖酒馆深木黑底（深木与皮革色调）
    fill_grad_round_rect(
        rt,
        0.0,
        0.0,
        width,
        height,
        10.0,
        rgba(28, 19, 22, 1.0),
        rgba(17, 11, 13, 1.0),
        false,
    );
    // 顶栏职业/警报旗帜渐变
    fill_grad_round_rect(rt, 1.5, 1.5, width - 3.0, header_h, 8.5, hc1, hc2, true);
    // 古铜内框 + 烫金外框双层立体装饰
    stroke_round_rect(
        rt,
        2.5,
        2.5,
        width - 5.0,
        height - 5.0,
        8.0,
        0.9,
        rgba(112, 78, 36, 0.45),
    );
    stroke_round_rect(rt, 0.8, 0.8, width - 1.6, height - 1.6, 10.0, 1.6, border_col);
    draw_gold_divider(rt, 8.0, header_h + 1.5, width - 8.0);

    // 四个角落的微缩菱形金钉（浓厚炉石卡牌面板游戏质感）
    let rivet = rgba(235, 192, 102, 0.85);
    fill_round_rect(rt, 5.0, 5.0, 4.0, 4.0, 1.5, rivet);
    fill_round_rect(rt, width - 9.0, height - 9.0, 4.0, 4.0, 1.5, rivet);
    fill_round_rect(rt, 5.0, height - 9.0, 4.0, 4.0, 1.5, rivet);

    // 右上角原生可点击关闭按钮 ×（坐标与 overlays.rs 命中区完全一致：右距 10~34, 顶距 10~34）
    let bx = width - 34.0;
    let by = 9.0;
    fill_round_rect(rt, bx, by, 24.0, 24.0, 5.0, rgba(20, 12, 14, 0.62));
    stroke_round_rect(rt, bx, by, 24.0, 24.0, 5.0, 1.0, rgba(218, 172, 76, 0.55));
    draw_text(
        rt,
        &res.font_center_bold,
        "×",
        bx,
        by - 1.0,
        24.0,
        24.0,
        rgba(246, 231, 203, 0.95),
    );
}

#[allow(dead_code)]
fn draw_stat_pills(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    x: f32,
    y: f32,
    w: f32,
    items: &[(&str, D2D1_COLOR_F, D2D1_COLOR_F)],
) {
    if items.is_empty() {
        return;
    }
    let gap = 6.0;
    let pill_w = (w - gap * ((items.len() - 1) as f32)) / (items.len() as f32);
    for (i, &(label, bg, fg)) in items.iter().enumerate() {
        let px = x + (i as f32) * (pill_w + gap);
        fill_round_rect(rt, px, y, pill_w, 27.0, 6.0, bg);
        stroke_round_rect(rt, px, y, pill_w, 27.0, 6.0, 0.8, rgba(212, 167, 86, 0.35));
        draw_text(rt, &res.font_center_bold, label, px, y, pill_w, 27.0, fg);
    }
}

/// 渲染左侧悬浮窗（对手追踪 / 战棋对手快照）
pub fn render_left_overlay(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    tiles: &mut TileRenderer<'_>,
    snap: &GameSnapshot,
    width: f32,
    height: f32,
    click_through: bool,
) -> Result<(), windows::core::Error> {
    if snap.mode != GameMode::Battlegrounds {
        return decks::render(rt, res, tiles, snap, width, height, true);
    }
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&theme::c7()));
    }

    // Firestone 深蓝/冰蓝扁平战棋面板
    let header_h = 36.0;
    theme::fill_rect(rt, 0.0, 0.0, width, height, theme::c7());
    theme::stroke_rect(rt, 0.0, 0.0, width, height, 1.0, theme::c1());
    theme::fill_rect(rt, 0.0, 0.0, width, header_h, theme::c6());
    theme::draw_line(rt, (0.0, header_h - 0.5), (width, header_h - 0.5), 1.0, theme::c1());
    // 右上角 × 关闭
    let cx = width - 19.0;
    let cy = header_h * 0.5;
    theme::draw_line(rt, (cx - 4.5, cy - 4.5), (cx + 4.5, cy + 4.5), 1.5, theme::c1());
    theme::draw_line(rt, (cx - 4.5, cy + 4.5), (cx + 4.5, cy - 4.5), 1.5, theme::c1());

    let pad = 8.0;
    let inner_w = width - pad * 2.0;
    let mut y = header_h + 8.0;
    let footer_h = 24.0;

    if snap.mode == GameMode::Battlegrounds {
        draw_text(
            rt,
            &res.font_title_fs,
            "酒馆战棋 · 对手情报",
            pad,
            0.0,
            inner_w - 30.0,
            header_h,
            theme::c1(),
        );
        if snap.bg_opponents.is_empty() {
            draw_text(
                rt,
                &res.font_body_wrap,
                "尚未与对手交战。\n进入战斗回合后将自动记录对手星级、流派、战力与核心随从快照。",
                pad,
                y + 8.0,
                inner_w,
                140.0,
                theme::c2(),
            );
        } else {
            for opp in &snap.bg_opponents {
                let card_h = 56.0 + (opp.last_board.len().min(4) as f32) * 19.0;
                if y + card_h > height - footer_h - 4.0 {
                    break;
                }
                theme::fill_rect(rt, pad, y, inner_w, card_h, theme::c6());
                theme::stroke_rect(rt, pad, y, inner_w, card_h, 1.0, theme::c3());
                draw_text(
                    rt,
                    &res.font_title_fs,
                    &format!("{} · {}本 {}流", opp.hero_name, opp.tech_level, opp.dominant_tribe),
                    pad + 8.0,
                    y + 4.0,
                    inner_w - 16.0,
                    20.0,
                    theme::gold(),
                );
                draw_text(
                    rt,
                    &res.font_small,
                    &format!(
                        "血甲 {}+{} | 战力 {} | 三连 {} (T{})",
                        opp.health, opp.armor, opp.estimated_power, opp.triples, opp.last_seen_turn
                    ),
                    pad + 8.0,
                    y + 24.0,
                    inner_w - 16.0,
                    18.0,
                    theme::c1(),
                );
                let mut my = y + 44.0;
                for m in opp.last_board.iter().take(4) {
                    let kw = if m.keywords.is_empty() {
                        String::new()
                    } else {
                        format!(" [{}]", m.keywords.join("/"))
                    };
                    draw_text(
                        rt,
                        &res.font_small,
                        &format!("• {} {}/{}{}", m.name, m.attack, m.health, kw),
                        pad + 10.0,
                        my,
                        inner_w - 16.0,
                        18.0,
                        theme::rgb(theme::CARD_NAME_HEX, 0.96),
                    );
                    my += 19.0;
                }
                y += card_h + 6.0;
            }
        }
    }

    theme::draw_line(rt, (0.0, height - footer_h), (width, height - footer_h), 1.0, theme::c4());
    draw_text(
        rt,
        &res.font_small,
        if click_through {
            "鼠标穿透已开 (Ctrl+Shift+T)"
        } else {
            "点右上角 × 关闭 · 拖顶栏移动"
        },
        pad,
        height - footer_h,
        inner_w,
        footer_h,
        theme::c2(),
    );

    unsafe { rt.EndDraw(None, None) }
}

/// 渲染右侧悬浮窗（己方实时套牌/竞技场套牌 + 官方原画卡条 + 抽率 + 法力曲线 + 每日任务）
pub fn render_right_overlay(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    tiles: &mut TileRenderer<'_>,
    snap: &GameSnapshot,
    width: f32,
    height: f32,
) -> Result<(), windows::core::Error> {
    if snap.mode != GameMode::Battlegrounds {
        return decks::render(rt, res, tiles, snap, width, height, false);
    }
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&theme::c7()));
    }

    // Firestone 深蓝/冰蓝扁平战棋面板
    let header_h = 36.0;
    theme::fill_rect(rt, 0.0, 0.0, width, height, theme::c7());
    theme::stroke_rect(rt, 0.0, 0.0, width, height, 1.0, theme::c1());
    theme::fill_rect(rt, 0.0, 0.0, width, header_h, theme::c6());
    theme::draw_line(rt, (0.0, header_h - 0.5), (width, header_h - 0.5), 1.0, theme::c1());
    let cx = width - 19.0;
    let cy = header_h * 0.5;
    theme::draw_line(rt, (cx - 4.5, cy - 4.5), (cx + 4.5, cy + 4.5), 1.5, theme::c1());
    theme::draw_line(rt, (cx - 4.5, cy + 4.5), (cx + 4.5, cy - 4.5), 1.5, theme::c1());

    let pad = 6.0;
    let inner_w = width - pad * 2.0;
    let footer_h = 24.0;
    let draft = false;
    let title = if !snap.my_name.is_empty() {
        format!("酒馆战棋 · {}", snap.my_name)
    } else {
        "酒馆战棋 · 我方".to_string()
    };
    draw_text(
        rt,
        &res.font_title_fs,
        &title,
        pad + 2.0,
        0.0,
        inner_w - 30.0,
        header_h,
        theme::c1(),
    );

    let mut y = header_h + 6.0;
    let quest_count = if height < 360.0 { 0 } else { snap.quests.len().min(2) };
    let quest_area_h = if quest_count > 0 {
        22.0 + (quest_count as f32) * 26.0
    } else {
        0.0
    };
    let deck_area_bottom = height - footer_h - quest_area_h - 4.0;

    // 顶部三格汇总（星级 / 铸币 / 血甲）
    let pills = [
        (format!("{} 本", snap.bg_tier), theme::gold()),
        (format!("铸币 {}", snap.bg_gold), rgba(0x55, 0xa8, 0xff, 1.0)),
        (format!("血 {}+{}", snap.my_hero_hp, snap.my_hero_armor), theme::rgb(theme::WIN_GREEN, 1.0)),
    ];
    let pw = (inner_w - 8.0) / 3.0;
    for (i, (txt, col)) in pills.iter().enumerate() {
        let px = pad + i as f32 * (pw + 4.0);
        theme::fill_rect(rt, px, y, pw, 24.0, theme::c5());
        theme::stroke_rect(rt, px, y, pw, 24.0, 1.0, theme::c3());
        draw_text(rt, &res.font_tiny_center, txt, px, y, pw, 24.0, *col);
    }
    y += 30.0;

    draw_text(rt, &res.font_zone_left, "酒馆商店随从", pad + 2.0, y, inner_w, 20.0, theme::c1());
    y += 22.0;
    for m in &snap.bg_shop {
        if y + theme::CARD_STEP > deck_area_bottom {
            break;
        }
        let view = DeckCardView {
            card_id: m.card_id.clone(),
            name: m.name.clone(),
            cost: m.tech_level,
            rarity: "RARE".to_string(),
            card_type: m.card_type.clone(),
            remaining: 1,
            total: 1,
            ..Default::default()
        };
        let stat = format!("{}/{}", m.attack, m.remaining_health().max(m.health));
        theme::draw_firestone_card(
            rt,
            res,
            tiles,
            pad,
            y,
            inner_w,
            theme::CARD_H,
            &view,
            theme::CardDrawOpts {
                color_mana_cost: true,
                right_tag: Some(&stat),
                ..Default::default()
            },
        );
        y += theme::CARD_STEP;
    }

    y += 4.0;
    if y + 40.0 < deck_area_bottom {
        draw_text(rt, &res.font_zone_left, "我方场上阵容", pad + 2.0, y, inner_w, 20.0, theme::gold());
        y += 22.0;
        for m in &snap.my_board {
            if y + theme::CARD_STEP > deck_area_bottom {
                break;
            }
            let view = DeckCardView {
                card_id: m.card_id.clone(),
                name: m.name.clone(),
                cost: m.tech_level.max(1),
                rarity: if m.divine_shield { "LEGENDARY" } else { "COMMON" }.to_string(),
                card_type: m.card_type.clone(),
                remaining: 1,
                total: 1,
                ..Default::default()
            };
            let stat = format!("{}/{}", m.attack, m.remaining_health().max(m.health));
            theme::draw_firestone_card(
                rt,
                res,
                tiles,
                pad,
                y,
                inner_w,
                theme::CARD_H,
                &view,
                theme::CardDrawOpts {
                    color_mana_cost: true,
                    right_tag: Some(&stat),
                    ..Default::default()
                },
            );
            y += theme::CARD_STEP;
        }
    }

    if quest_count > 0 {
        let mut qy = deck_area_bottom + 2.0;
        theme::draw_line(rt, (0.0, qy), (width, qy), 1.0, theme::c4());
        qy += 3.0;
        draw_text(rt, &res.font_zone_left, "任务进度", pad + 2.0, qy, inner_w, 18.0, theme::c2());
        qy += 19.0;
        for q in snap.quests.iter().take(quest_count) {
            theme::fill_rect(rt, pad, qy, inner_w, 22.0, theme::c6());
            let ratio = if q.target > 0 {
                (q.current as f32 / q.target as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            if ratio > 0.01 {
                theme::fill_rect(
                    rt,
                    pad,
                    qy,
                    inner_w * ratio,
                    22.0,
                    if q.completed { theme::rgb(theme::WIN_GREEN, 0.28) } else { theme::c5() },
                );
            }
            theme::stroke_rect(rt, pad, qy, inner_w, 22.0, 1.0, theme::c4());
            draw_text(rt, &res.font_small, &q.name, pad + 6.0, qy, inner_w - 56.0, 22.0, theme::c1());
            draw_text(
                rt,
                &res.font_right_fs,
                &format!("{}/{}", q.current, q.target),
                pad + inner_w - 52.0,
                qy,
                46.0,
                22.0,
                if q.completed { theme::rgb(theme::WIN_GREEN, 1.0) } else { theme::gold() },
            );
            qy += 24.0;
        }
    }

    theme::draw_line(rt, (0.0, height - footer_h), (width, height - footer_h), 1.0, theme::c4());
    draw_text(
        rt,
        &res.font_small,
        if snap.is_demo {
            "演示预览 · Ctrl+Shift+D 设置"
        } else if draft {
            "Ctrl+Shift+S 重新识别"
        } else {
            "Ctrl+Shift+H 显隐 · D 设置"
        },
        pad,
        height - footer_h,
        inner_w,
        footer_h,
        theme::c2(),
    );

    unsafe { rt.EndDraw(None, None) }
}

// 与原生窗口区域共用坐标，三张卡之间保留可直接操作的游戏画面。
pub fn opponent_bounds(width: f32, slot: usize, n: usize) -> D2D_RECT_F {
    let cell = width / n.max(1) as f32;
    let center = cell * (slot as f32 + 0.5);
    let offset = 2. * (slot as f32 + 0.5) / n.max(1) as f32 - 1.;
    let y = if n < 4 {
        42.
    } else {
        44. - 42. * (offset - 0.07).powi(2)
    };
    let half = ((cell - 3.) * 0.5).clamp(5., 17.);
    D2D_RECT_F {
        left: center - half,
        right: center + half,
        top: y.max(0.),
        bottom: y.max(0.) + 42.,
    }
}
pub fn badge_bounds(width: f32, slot: usize, opening: usize) -> (f32, f32) {
    let cell = width / opening.max(3) as f32;
    let w = if opening == 0 {
        (cell * 0.74).min(204.)
    } else {
        (cell - 8.).min(214.)
    };
    (cell * (slot as f32 + 0.5) - w / 2., w)
}

fn draw_rates(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    tiles: &mut TileRenderer<'_>,
    snap: &GameSnapshot,
    advice: &AiAdvice,
    width: f32,
    height: f32,
) {
    for slot in 0..3 {
        let (x, w) = badge_bounds(width, slot, 0);
        let pick = advice.arena_picks.iter().find(|p| p.slot == slot);
        let hero = snap.arena_draft.hero_rows.iter().find(|r| r.slot == Some(slot));
        let best = pick.is_some_and(|p| p.recommended) || hero.is_some_and(|r| r.recommended);
        let (base, edge, accent) = if best {
            (
                rgba(0x10, 0x15, 0x30, 1.0),
                rgba(0xff, 0xb9, 0x48, 1.0),
                rgba(0xff, 0xb9, 0x48, 1.0),
            )
        } else {
            (
                rgba(0x07, 0x08, 0x1f, 1.0),
                rgba(0x9f, 0xb6, 0xd7, 0.90),
                rgba(0xff, 0xe3, 0xba, 1.0),
            )
        };
        let radius = height * 0.5;
        fill_round_rect(rt, x, 0., w, height, radius, base);
        stroke_round_rect(
            rt,
            x + 1.,
            1.,
            w - 2.,
            height - 2.,
            radius - 1.,
            if best { 1.5 } else { 0.8 },
            edge,
        );
        if snap.arena_draft.choosing_hero() {
            use crate::ai::picks::heroes::HeroRow;
            if let Some(row) = hero {
                let name = format!("{}{}", if best { "★ " } else { "" }, row.name);
                let rates = format!(
                    "选取≈{}  胜率 {}",
                    HeroRow::rate(row.estimated_pick),
                    HeroRow::rate(row.win_rate)
                );
                draw_text(rt, &res.font_center_bold, &name, x, 0., w, height * 0.52, accent);
                draw_text(
                    rt,
                    &res.font_center_bold,
                    &rates,
                    x,
                    height * 0.48,
                    w,
                    height * 0.47,
                    rgba(174, 222, 211, 1.),
                );
            } else {
                draw_text(rt, &res.font_center_bold, "职业待识别", x, 0., w, height, accent);
            }
            continue;
        }
        let Some(p) = pick else {
            draw_text(
                rt,
                &res.font_center_bold,
                if snap
                    .arena_draft
                    .choice_frame
                    .as_ref()
                    .is_some_and(|f| f.obscured(slot))
                {
                    "移开鼠标以显示卡名"
                } else {
                    "卡牌待识别"
                },
                x,
                0.,
                w,
                height,
                rgba(211, 199, 181, 1.),
            );
            continue;
        };
        tiles.hits.push(CardHit {
            id: p.card.id.clone(),
            rect: D2D_RECT_F {
                left: x,
                top: 0.,
                right: x + w,
                bottom: height,
            },
        });
        let name = if best {
            format!("★ {}", p.card.name)
        } else {
            p.card.name.clone()
        };
        draw_text(
            rt,
            &res.font_center_bold,
            &name,
            x + 5.,
            0.,
            w - 10.,
            height * 0.53,
            if best { accent } else { rgba(255, 247, 230, 1.) },
        );
        let rate = |n: Option<crate::ai::picks::Counts>| {
            n.map(|v| format!("{:.1}%", v.percent()))
                .unwrap_or_else(|| "—".into())
        };
        let mint = rgba(174, 222, 211, 1.);
        if p.counts.is_none() && p.class_counts.is_none() {
            draw_text(
                rt,
                &res.font_center_bold,
                "暂无选取数据",
                x,
                height * 0.49,
                w,
                height * 0.46,
                mint,
            );
        } else {
            draw_text(
                rt,
                &res.font_center_bold,
                &format!("全选 {}", rate(p.counts)),
                x + 4.,
                height * 0.49,
                w * 0.5 - 4.,
                height * 0.46,
                accent,
            );
            draw_text(
                rt,
                &res.font_center_bold,
                &format!("职业 {}", rate(p.class_counts)),
                x + w * 0.5,
                height * 0.49,
                w * 0.5 - 4.,
                height * 0.46,
                mint,
            );
        }
    }
}

/// 留换和选牌共用一个裁剪后的窗口，各张牌之间的空隙完全穿透。
pub fn render_badges(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    tiles: &mut TileRenderer<'_>,
    snap: &GameSnapshot,
    advice: &AiAdvice,
    width: f32,
    height: f32,
) -> Result<(), windows::core::Error> {
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&theme::c7()));
    }
    let count = snap.opening_count();
    let disc = snap.discover_count();
    if snap.mode == GameMode::ArenaDraft {
        draw_rates(rt, res, tiles, snap, advice, width, height);
    } else if disc > 0 {
        for (slot, c) in snap.current_choices.iter().take(disc).enumerate() {
            let (x, w) = badge_bounds(width, slot, disc);
            let in_deck: i32 = snap
                .my_deck_remaining
                .iter()
                .filter(|d| d.card_id == c.card_id)
                .map(|d| d.remaining)
                .sum();
            let in_hand = snap.my_hand.iter().filter(|e| e.card_id == c.card_id).count() as i32;
            let played: i32 = snap
                .my_played_cards
                .iter()
                .filter(|d| d.card_id == c.card_id)
                .map(|d| d.total)
                .sum();
            let mut parts = Vec::new();
            if in_deck > 0 {
                parts.push(format!("牌库 ×{in_deck}"));
            }
            if in_hand > 0 {
                parts.push(format!("手牌 ×{in_hand}"));
            }
            if played > 0 {
                parts.push(format!("已出 ×{played}"));
            }
            if !c.discover_note.is_empty() {
                parts.push(c.discover_note.clone());
            }
            let sub = if parts.is_empty() {
                "牌库/手牌暂无".to_string()
            } else {
                parts.join(" · ")
            };
            let radius = height * 0.5;
            fill_round_rect(rt, x, 0., w, height, radius, theme::c7());
            stroke_round_rect(rt, x + 1., 1., w - 2., height - 2., radius - 1., 1.3, theme::gold());
            let title = format!("{}费 · {}", c.cost, decks::shorten(&c.name, 7));
            draw_text(rt, &res.font_center_bold, &title, x + 6., 1., w - 12., height * 0.52, theme::gold());
            draw_text(rt, &res.font_tiny_center, &sub, x + 6., height * 0.48, w - 12., height * 0.46, theme::c1());
        }
    } else if snap.opponent_slots() > 0 {
        widgets::render_opponent_hand_badges(rt, res, tiles, &snap.opp_hand, width, &snap.table.options);
    } else if count > 0 && advice.mulligan_tips.len() == count {
        for (slot, tip) in advice.mulligan_tips.iter().enumerate() {
            let (x, w) = badge_bounds(width, slot, count);
            let (bg, accent) = match tip.keep {
                Some(true) => (rgba(0x07, 0x18, 0x1e, 1.0), rgba(0x61, 0xff, 0x47, 1.0)),
                Some(false) => (rgba(0x18, 0x09, 0x1f, 1.0), rgba(0xff, 0x6b, 0x6b, 1.0)),
                None => (rgba(0x07, 0x08, 0x1f, 1.0), rgba(0x9f, 0xb6, 0xd7, 1.0)),
            };
            let radius = height * 0.5;
            fill_round_rect(rt, x, 0., w, height, radius, bg);
            stroke_round_rect(
                rt,
                x + 1.,
                1.,
                w - 2.,
                height - 2.,
                radius - 1.,
                1.,
                D2D1_COLOR_F { a: 0.78, ..accent },
            );
            draw_text_shadow(
                rt,
                &res.font_center_bold,
                tip.label(),
                x + 6.,
                0.,
                44.,
                height,
                accent,
            );
            fill_round_rect(
                rt,
                x + 50.,
                height * 0.21,
                1.,
                height * 0.58,
                0.,
                D2D1_COLOR_F { a: 0.52, ..accent },
            );
            let available = w - 72.;
            let name = decks::shorten(&tip.card_name, (available / 13.8) as usize);
            let reason = decks::shorten(&tip.reason, (available / 11.8) as usize);
            draw_text(
                rt,
                &res.font_card,
                &name,
                x + 60.,
                1.,
                available,
                height * 0.51,
                rgba(255, 246, 224, 1.),
            );
            draw_text(
                rt,
                &res.font_small,
                &reason,
                x + 60.,
                height * 0.46,
                available,
                height * 0.46,
                rgba(231, 224, 217, 1.),
            );
        }
    }
    unsafe { rt.EndDraw(None, None) }
}

pub fn render_card_preview(
    rt: &ID2D1RenderTarget,
    res: &D2dResources,
    images: &mut TileRenderer<'_>,
    view: &crate::carddb::preview::CardPreview,
    full_w: f32,
    h: f32,
    pass: bool,
) -> Result<(), windows::core::Error> {
    let full_h = h;
    let h = h.min(396.);
    let w = if view.card.is_some() { 264.0 } else { 0. };
    let pure_card = view.card.is_some()
        && view.candidates.is_empty()
        && view.effects.is_empty()
        && view.impact.is_none();
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&theme::c7()));
    }
    if pure_card {
        // 纯单卡预览：无内框柔和冰蓝外发光圆角，贴近 Firestone 悬浮卡面质感
        fill_round_rect(rt, 0.0, 0.0, full_w, full_h, 12.0, theme::c7());
        stroke_round_rect(rt, 1.0, 1.0, full_w - 2.0, full_h - 2.0, 11.0, 1.2, theme::rgb(theme::C1, 0.65));
        stroke_round_rect(rt, 2.5, 2.5, full_w - 5.0, full_h - 5.0, 9.5, 2.5, theme::rgb(theme::C1, 0.16));
    } else {
        // Firestone 冰蓝微光外框（无暖木色）
        theme::fill_rect(rt, 0.0, 0.0, full_w, full_h, theme::c7());
        theme::stroke_rect(rt, 0.0, 0.0, full_w, full_h, 1.0, theme::c1());
        theme::stroke_rect(rt, 1.5, 1.5, full_w - 3.0, full_h - 3.0, 2.0, theme::rgb(theme::C1, 0.22));
    }
    if let Some(card) = &view.card {
        if !pure_card {
            theme::fill_rect(rt, 4.0, 4.0, w - 8.0, h - 8.0, theme::c6());
            theme::stroke_rect(rt, 4.0, 4.0, w - 8.0, h - 8.0, 1.0, theme::c3());
        }
        if let Some(bmp) = get_card_tile_bitmap(rt, images, &card.id) {
            unsafe {
                let size = bmp.GetSize();
                let scale = ((w - 6.) / size.width).min((h - 6.) / size.height);
                let x = (w - size.width * scale) * 0.5;
                let y = (h - size.height * scale) * 0.5;
                rt.DrawBitmap(
                    bmp,
                    Some(&D2D_RECT_F {
                        left: x,
                        top: y,
                        right: w - x,
                        bottom: h - y,
                    }),
                    1.,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        } else {
            draw_text(
                rt,
                &res.font_title,
                &format!("{} 费 · {}", card.cost, card.name),
                16.,
                14.,
                w - 32.,
                40.,
                rgba(254, 221, 142, 1.),
            );
            theme::draw_line(rt, (12., 62.), (w - 12., 62.), 1.0, theme::c3());
            draw_text(
                rt,
                &res.font_body_wrap,
                &card.clean_text(),
                16.,
                80.,
                w - 32.,
                h - 136.,
                rgba(255, 244, 227, 1.),
            );
            if card.health > 0 {
                draw_text(
                    rt,
                    &res.font_section,
                    &format!("攻击 {}     生命 {}", card.attack, card.health),
                    16.,
                    h - 45.,
                    w - 32.,
                    30.,
                    rgba(236, 194, 131, 1.),
                );
            }
        }
    }
    let x = w + 14.;
    let body = full_w - x - 14.;
    let gold = theme::c1();
    let cream = theme::rgb(theme::CARD_NAME_HEX, 1.0);
    let muted = theme::c2();
    if let Some(linked) = view.impact.as_ref().filter(|_| view.candidates.is_empty()) {
        impact::draw(rt, res, images, linked, view.impact_start, x, 0., body, full_h);
    } else if body > 80. {
        let discover = !view.candidates.is_empty();
        let title = if !view.heading.is_empty() {
            view.heading.clone()
        } else if view.card.is_none() {
            format!("对手奥秘候选  ·  {} 种", view.candidates.len())
        } else if discover {
            format!("可能发现  ·  {} 种", view.candidates.len())
        } else if view.card.as_ref().is_some_and(|c| c.has_mechanic("CHOOSE_ONE")) {
            "抉择  ·  选择一个效果".into()
        } else {
            "效果详解".into()
        };
        draw_text_shadow(rt, &res.font_title, &title, x, 8., body, 26., gold);
        theme::draw_line(rt, (x, 38.), (x + body, 38.), 1.0, theme::c3());
        if discover {
            use crate::carddb::preview::VISIBLE;
            draw_text(
                rt,
                &res.font_right,
                &format!(
                    "{} – {}   /   {}",
                    view.start + 1,
                    (view.start + VISIBLE).min(view.candidates.len()),
                    view.candidates.len()
                ),
                x,
                8.,
                body,
                25.,
                muted,
            );
            // 大图与源牌共用完整中文卡图缓存。离线时保留可读的费用、数值与文字。
            let cw = body / 3.;
            let ch = if view.card.is_none() && view.candidates.len() <= 3 {
                full_h - 82.
            } else {
                (full_h - 82.) / 2.
            };
            for (i, c) in view.candidates.iter().skip(view.start).take(VISIBLE).enumerate() {
                let left = x + (i % 3) as f32 * cw;
                let top = 40. + (i / 3) as f32 * ch;
                if let Some(bmp) = get_card_tile_bitmap(rt, images, &c.id) {
                    unsafe {
                        let size = bmp.GetSize();
                        let scale = (cw / size.width).min(ch / size.height);
                        let dx = (cw - size.width * scale) / 2.;
                        let dy = (ch - size.height * scale) / 2.;
                        rt.DrawBitmap(
                            bmp,
                            Some(&D2D_RECT_F {
                                left: left + dx,
                                top: top + dy,
                                right: left + cw - dx,
                                bottom: top + ch - dy,
                            }),
                            1.,
                            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            None,
                        );
                    }
                } else {
                    theme::fill_rect(rt, left + 6., top + 10., cw - 12., ch - 20., theme::c6());
                    theme::stroke_rect(rt, left + 6., top + 10., cw - 12., ch - 20., 1., theme::c1());
                    draw_text(
                        rt,
                        &res.font_card,
                        &format!("{} 费 · {}", c.cost, c.name),
                        left + 16.,
                        top + 23.,
                        cw - 32.,
                        29.,
                        gold,
                    );
                    theme::draw_line(rt, (left + 16., top + 61.), (left + cw - 16., top + 61.), 1.0, theme::c3());
                    draw_text(
                        rt,
                        &res.font_body_wrap,
                        &c.clean_text(),
                        left + 16.,
                        top + 75.,
                        cw - 32.,
                        ch - 137.,
                        cream,
                    );
                    if c.health > 0 {
                        draw_text(
                            rt,
                            &res.font_section,
                            &format!("攻击 {}    生命 {}", c.attack, c.health),
                            left + 16.,
                            top + ch - 57.,
                            cw - 32.,
                            29.,
                            gold,
                        );
                    }
                }
            }
            if let Some(linked) = &view.impact {
                impact::draw(
                    rt,
                    res,
                    images,
                    linked,
                    view.impact_start,
                    14.,
                    400.,
                    236.,
                    full_h - 400.,
                );
            }
            let mut y = 409.;
            for (heading, desc) in view.effects.iter().filter(|_| view.impact.is_none()) {
                if y + 60. > full_h {
                    break;
                }
                draw_text(rt, &res.font_card, heading, 14., y, 236., 22., gold);
                draw_text(rt, &res.font_body_wrap, desc, 14., y + 24., 236., 44., cream);
                y += 68.;
            }
            theme::draw_line(rt, (x, full_h - 39.), (x + body, full_h - 39.), 1.0, theme::c3());
            draw_text(
                rt,
                &res.font_small,
                &view.source,
                x,
                full_h - 35.,
                body * 0.54,
                28.,
                muted,
            );
            let action = if view.candidates.len() <= VISIBLE {
                "候选按费用排列"
            } else if pass {
                "按住 Shift，移入卡面区滚动浏览"
            } else {
                "按住 Shift 锁定  ·  滚轮上下浏览全部卡牌"
            };
            let rows = view.candidates.len().div_ceil(3) as f32;
            if rows > 2. {
                let track = full_h - 94.;
                theme::fill_rect(rt, full_w - 8., 46., 3., track, theme::c4());
                theme::fill_rect(
                    rt,
                    full_w - 8.,
                    46. + track * (view.start / 3) as f32 / rows,
                    3.,
                    2. * track / rows,
                    theme::c3(),
                );
            }
            draw_text(
                rt,
                &res.font_right,
                action,
                x + body * 0.5,
                full_h - 35.,
                body * 0.5,
                28.,
                gold,
            );
        } else if !view.heading.is_empty() {
            let mut y = 46.;
            for (heading, desc) in &view.effects {
                draw_text(rt, &res.font_card, heading, x, y, body, 22., gold);
                draw_text(rt, &res.font_body_wrap, desc, x, y + 23., body, 43., cream);
                y += 69.;
            }
        } else if let Some(card) = &view.card {
            let mut y = 48.;
            let head = card.clean_text();
            if !head.is_empty() && !card.has_mechanic("CHOOSE_ONE") {
                let lines = head.chars().count().div_ceil(17).clamp(1, 5) as f32;
                draw_text(rt, &res.font_body_wrap, &head, x, y, body, lines * 20., cream);
                y += lines * 20. + 12.;
            }
            let mut related_y = y;
            for c in view.related.iter().take(3) {
                if related_y + 91. > h {
                    break;
                }
                let mut offset = 0.;
                if let Some(bmp) = get_card_tile_bitmap(rt, images, &c.id) {
                    unsafe {
                        rt.DrawBitmap(
                            bmp,
                            Some(&D2D_RECT_F {
                                left: x,
                                top: related_y,
                                right: x + 66.,
                                bottom: related_y + 94.,
                            }),
                            1.,
                            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            None,
                        );
                    }
                    offset = 70.;
                }
                let detail = if c.card_type == "MINION" {
                    format!("{} 费 · {}/{}   {}", c.cost, c.attack, c.health, c.clean_text())
                } else {
                    c.clean_text()
                };
                draw_text(
                    rt,
                    &res.font_card,
                    &c.name,
                    x + offset,
                    related_y + 3.,
                    body - offset,
                    25.,
                    gold,
                );
                draw_text(
                    rt,
                    &res.font_small_wrap,
                    &detail,
                    x + offset,
                    related_y + 30.,
                    body - offset,
                    64.,
                    cream,
                );
                related_y += 99.;
            }
            y = related_y;
            if !view.source.is_empty() {
                draw_text(rt, &res.font_section, &view.source, x, y, body, 24., gold);
                y += 29.;
            }
            for (heading, desc) in &view.effects {
                if y + 52. > h {
                    break;
                }
                theme::draw_line(rt, (x, y), (x + body, y), 1.0, theme::c3());
                draw_text(rt, &res.font_card, heading, x, y + 4., body, 24., gold);
                let lines = desc.chars().count().div_ceil(17).clamp(1, 4) as f32;
                draw_text(
                    rt,
                    &res.font_body_wrap,
                    desc,
                    x,
                    y + 30.,
                    body,
                    (lines * 20.).min(h - y - 32.),
                    cream,
                );
                y += 37. + lines * 20.;
            }
        }
    }
    unsafe { rt.EndDraw(None, None) }
}

pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn as_pcwstr(wide: &[u16]) -> PCWSTR {
    PCWSTR(wide.as_ptr())
}
