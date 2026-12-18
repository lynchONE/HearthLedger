use crate::ai::AiAdvice;
use crate::carddb::tiles::TileCache;
use crate::gamestate::GameSnapshot;
use crate::ui::render::decks::PanelAction;
use crate::ui::render::widgets::{
    board_order_positions, counter_geometries, has_opp_info_circle, max_resources_geometries,
    max_resources_pills, opp_hand_circle_centers, render_arena_session_widget, render_board_order,
    render_counters, render_max_resources, render_quests_widget, render_secrets_helper,
    render_turn_timer, ArenaSessionSummary, SecretCardItem, BOARD_ORDER_R, OPP_CIRCLE_R,
    SECRETS_HEAD_H,
};
use crate::ui::render::{
    as_pcwstr, render_badges, render_card_preview, render_left_overlay, render_right_overlay,
    to_wide_null, CardHit, D2dResources, TileRenderer,
};
use crate::ui::tracker::WindowRect;
use crate::ui::tray::{
    CMD_COPY_LEFT, CMD_COPY_RIGHT, CMD_HIDE_LEFT, CMD_HIDE_RIGHT, CMD_HIDE_SECRETS,
    CMD_MINIMIZE_LEFT, CMD_MINIMIZE_RIGHT, CMD_MINIMIZE_SECRETS, CMD_OPEN_DASHBOARD,
    CMD_OPEN_DECKS, CMD_RESTORE_LEFT, CMD_RESTORE_RIGHT, CMD_RESTORE_SECRETS, WM_APP_REFRESH,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Arc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U;
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap, ID2D1HwndRenderTarget};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND,
};
use windows::Win32::Graphics::Gdi::ValidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongW, GetWindowRect,
    PostMessageW, RegisterClassW, SendMessageW, SetLayeredWindowAttributes,
    SetWindowDisplayAffinity, SetWindowLongW, SetWindowPos, ShowWindow, GWL_EXSTYLE, HTCAPTION,
    HTCLIENT, HWND_TOP, LWA_ALPHA, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_CAPTURECHANGED,
    WM_COMMAND, WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEHWHEEL,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_PAINT, WM_SIZE, WNDCLASSW,
    WS_CLIPCHILDREN, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayKind {
    Left,
    Right,
    Badges,
    Preview,
    Secrets,
    Timer,
    MyCounters,
    OppCounters,
    BoardOrder,
    MaxResources,
    Quests,
    ArenaSession,
}

impl OverlayKind {
    pub fn offset_key(self, minimized: bool) -> Option<&'static str> {
        match (self, minimized) {
            (OverlayKind::Left, false) => Some("left"),
            (OverlayKind::Left, true) => Some("left_min"),
            (OverlayKind::Right, false) => Some("right"),
            (OverlayKind::Right, true) => Some("right_min"),
            (OverlayKind::Secrets, false) => Some("secrets"),
            (OverlayKind::Secrets, true) => Some("secrets_min"),
            (OverlayKind::Timer, _) => Some("timer"),
            (OverlayKind::MyCounters, _) => Some("my_counters"),
            (OverlayKind::OppCounters, _) => Some("opp_counters"),
            (OverlayKind::MaxResources, _) => Some("max_resources"),
            (OverlayKind::Quests, _) => Some("quests"),
            (OverlayKind::ArenaSession, _) => Some("arena_session"),
            _ => None,
        }
    }
}

/// 渲染数据共享视图（UI 主线程单线程持有）
pub struct OverlayDataSource {
    pub snapshot: GameSnapshot,
    pub advice: AiAdvice,
    pub click_through: bool,
    pub lock_widgets: bool,
    pub hovered: Option<crate::carddb::preview::CardPreview>,
    pub board_impact: Option<Rc<crate::carddb::impact::Impact>>,
    pub collection: Rc<crate::collection::Collection>,
    pub secret_cards: Vec<SecretCardItem>,
    pub arena_session: ArenaSessionSummary,
}

/// 单块原生 Win32 + Direct2D 高 DPI 自适应置顶悬浮窗（支持 Firestone 直角/圆形/组合区域裁剪与拖动记忆）
pub struct OverlayWindow {
    pub hwnd: HWND,
    pub kind: OverlayKind,
    target: Option<ID2D1HwndRenderTarget>,
    tile_bitmaps: HashMap<String, ID2D1Bitmap>,
    tile_cache: Arc<TileCache>,
    host_hwnd_raw: Arc<AtomicIsize>,
    res: Rc<D2dResources>,
    data: Rc<RefCell<OverlayDataSource>>,
    visible: bool,
    scale: f32,
    base_rect: WindowRect,
    last_rect: WindowRect,
    pub drag_offset: (i32, i32),
    pub min_drag_offset: (i32, i32),
    min_drag_start: Option<(i32, i32)>,
    last_alpha: u8,
    last_hide_capture: bool,
    region_key: Option<Vec<i32>>,
    last_click_through: bool,
    hits: Vec<CardHit>,
    pub panel: super::render::decks::Panel,
    last_hover_sig: i64,
}

struct WindowUserData {
    ptr: *mut OverlayWindow,
}

pub fn shift_pressed() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT};
    unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) < 0 }
}

pub const WM_PREVIEW_SCROLL: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 5;
pub const WM_APP_PERSIST_LAYOUT: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 6;
const OVERLAY_CLASS_NAME: &str = "HearthLedgerDirect2DOverlayClass";

impl OverlayWindow {
    pub fn register_class() -> Result<(), String> {
        unsafe {
            let hinst =
                GetModuleHandleW(PCWSTR::null()).map_err(|e| format!("获取模块句柄失败: {}", e))?;
            let cls = to_wide_null(OVERLAY_CLASS_NAME);
            let wc = WNDCLASSW {
                lpfnWndProc: Some(overlay_wnd_proc),
                hIcon: super::icon::load(false)?,
                hInstance: hinst.into(),
                lpszClassName: as_pcwstr(&cls),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            Ok(())
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create(
        kind: OverlayKind,
        title: &str,
        rect: WindowRect,
        scale: f32,
        opacity: f32,
        click_through: bool,
        res: Rc<D2dResources>,
        data: Rc<RefCell<OverlayDataSource>>,
        tile_cache: Arc<TileCache>,
        host_hwnd_raw: Arc<AtomicIsize>,
    ) -> Result<Box<Self>, String> {
        let mut boxed = Box::new(Self {
            hwnd: HWND::default(),
            kind,
            target: None,
            tile_bitmaps: HashMap::new(),
            tile_cache,
            host_hwnd_raw,
            res,
            data,
            visible: false,
            scale: scale.clamp(0.85, 2.8),
            base_rect: rect,
            last_rect: rect,
            drag_offset: (0, 0),
            min_drag_offset: (0, 0),
            min_drag_start: None,
            last_alpha: 255,
            last_hide_capture: false,
            region_key: None,
            last_click_through: click_through,
            hits: Vec::new(),
            panel: Default::default(),
            last_hover_sig: -1,
        });

        unsafe {
            let hinst =
                GetModuleHandleW(PCWSTR::null()).map_err(|e| format!("获取模块句柄失败: {}", e))?;
            let cls = to_wide_null(OVERLAY_CLASS_NAME);
            let ttl = to_wide_null(title);

            let mut ex_style = WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE;
            if click_through {
                ex_style |= WS_EX_TRANSPARENT;
            }

            let raw_ptr: *mut OverlayWindow = &mut *boxed;
            let user_data = Box::into_raw(Box::new(WindowUserData { ptr: raw_ptr }));

            let hwnd = CreateWindowExW(
                ex_style,
                as_pcwstr(&cls),
                as_pcwstr(&ttl),
                WS_POPUP | WS_CLIPCHILDREN,
                rect.left,
                rect.top,
                rect.width().max(1),
                rect.height().max(1),
                HWND::default(),
                None,
                hinst,
                Some(user_data as *const _),
            )
            .map_err(|e| format!("创建原生悬浮窗 {} 失败: {}", title, e))?;

            boxed.hwnd = hwnd;

            // 禁用 Win11 默认圆角与系统灰色外框，确保与 Firestone 直角扁平及圆形裁剪完全一致
            let no_round = DWMWCP_DONOTROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&no_round as *const windows::Win32::Graphics::Dwm::DWM_WINDOW_CORNER_PREFERENCE)
                    .cast(),
                std::mem::size_of_val(&no_round) as u32,
            );
            let no_border = DWMWA_COLOR_NONE;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                (&no_border as *const u32).cast(),
                std::mem::size_of_val(&no_border) as u32,
            );

            boxed.set_opacity(opacity);
            boxed.target = boxed.res.create_target(hwnd, boxed.scale).ok();
        }

        Ok(boxed)
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn set_scale(&mut self, scale: f32) {
        let s = scale.clamp(0.75, 2.8);
        if (s - self.scale).abs() < 0.01 {
            return;
        }
        self.scale = s;
        if let Some(ref rt) = self.target {
            let dpi = 96.0 * s;
            unsafe {
                rt.SetDpi(dpi, dpi);
            }
        }
        self.request_repaint();
    }

    pub fn set_opacity(&mut self, opacity: f32) {
        let alpha = (opacity.clamp(0.40, 1.0) * 255.0).round() as u8;
        if alpha == self.last_alpha && self.visible {
            return;
        }
        self.last_alpha = alpha;
        unsafe {
            let _ = SetLayeredWindowAttributes(self.hwnd, COLORREF(0), alpha, LWA_ALPHA);
        }
    }

    pub fn set_hide_from_capture(&mut self, hide: bool) {
        if hide == self.last_hide_capture {
            return;
        }
        self.last_hide_capture = hide;
        unsafe {
            let _ = SetWindowDisplayAffinity(
                self.hwnd,
                if hide { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE },
            );
        }
    }

    pub fn set_click_through(&mut self, enabled: bool) {
        if enabled == self.last_click_through {
            return;
        }
        self.last_click_through = enabled;
        unsafe {
            let cur = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
            let next = if enabled {
                cur | WS_EX_TRANSPARENT.0
            } else {
                cur & !WS_EX_TRANSPARENT.0
            };
            SetWindowLongW(self.hwnd, GWL_EXSTYLE, next as i32);
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOP,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }

    /// 按窗口类型构建精准 GDI 裁剪区域（空隙完全透明且穿透）
    fn update_region(&mut self, rect: WindowRect, scale: f32) {
        use windows::Win32::Graphics::Gdi::{
            CombineRgn, CreateEllipticRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject,
            SetWindowRgn, HRGN, RGN_OR,
        };
        let w = rect.width().max(1);
        let h = rect.height().max(1);
        let sb = scale.to_bits() as i32;
        let px = |v: f32| (v * scale).round() as i32;

        let key = match self.kind {
            OverlayKind::Left | OverlayKind::Right | OverlayKind::Secrets if self.panel.minimized => {
                vec![1, w, h]
            }
            OverlayKind::Timer => vec![2, w, h, sb],
            OverlayKind::ArenaSession => vec![9, w, h, sb],
            OverlayKind::BoardOrder => {
                let ds = self.data.borrow();
                let pts = board_order_positions(&ds.snapshot, w as f32 / scale, h as f32 / scale);
                let mut k = vec![6, w, h, sb, pts.len() as i32];
                for (cx, cy, _, _) in pts {
                    k.push(cx.round() as i32);
                    k.push(cy.round() as i32);
                }
                k
            }
            OverlayKind::MyCounters | OverlayKind::OppCounters => {
                let left = self.kind == OverlayKind::OppCounters;
                let ds = self.data.borrow();
                let items = super::render::decks::collect_counters(&ds.snapshot, left);
                let mut k = vec![3, w, h, sb, items.len() as i32];
                for it in &items {
                    k.push(it.slot as i32);
                    k.push(it.value.len() as i32);
                }
                k
            }
            OverlayKind::MaxResources => {
                let ds = self.data.borrow();
                let pills = max_resources_pills(&ds.snapshot);
                let mut k = vec![7, w, h, sb, pills.len() as i32];
                for (t, e, hp) in pills {
                    k.push(t.len() as i32);
                    k.push((e as i32) | ((hp as i32) << 1));
                }
                k
            }
            OverlayKind::Preview => {
                let ds = self.data.borrow();
                let pure = ds.hovered.as_ref().is_some_and(|v| {
                    v.card.is_some()
                        && v.candidates.is_empty()
                        && v.effects.is_empty()
                        && v.impact.is_none()
                });
                if pure {
                    vec![8, w, h, sb]
                } else {
                    vec![]
                }
            }
            OverlayKind::Badges => {
                let ds = self.data.borrow();
                let opening = ds.snapshot.opening_count();
                let disc = ds.snapshot.discover_count();
                let slots = ds.snapshot.opponent_slots();
                let draft = ds.snapshot.mode == crate::gamestate::GameMode::ArenaDraft;
                if draft {
                    vec![5, w, h, sb, 0]
                } else if disc > 0 {
                    vec![5, w, h, sb, disc as i32]
                } else if slots > 0 {
                    let opt = &ds.snapshot.table.options;
                    let mut k = vec![
                        4,
                        w,
                        h,
                        sb,
                        slots as i32,
                        (opt.show_opp_turn_draw as i32) | ((opt.show_opp_seq_info as i32) << 1),
                    ];
                    for c in ds.snapshot.opp_hand.iter().take(16) {
                        let bits = (has_opp_info_circle(c) as i32)
                            | (((c.is_created && !c.is_coin) as i32) << 1)
                            | ((c.drawn_by_effect as i32) << 2)
                            | (((c.clue.forged || (opt.show_opp_seq_info && c.seq_index > 0)) as i32) << 3);
                        k.push(bits);
                    }
                    k
                } else if opening > 0 {
                    vec![5, w, h, sb, opening as i32]
                } else {
                    vec![]
                }
            }
            _ => vec![],
        };

        if self.region_key.as_ref() == Some(&key) {
            return;
        }
        unsafe {
            let region = if key.is_empty() {
                HRGN::default()
            } else {
                match key[0] {
                    1 => CreateEllipticRgn(0, 0, w + 1, h + 1),
                    2 => {
                        let d = px(20.0).max(8);
                        CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d)
                    }
                    3 => {
                        let left = self.kind == OverlayKind::OppCounters;
                        let ds = self.data.borrow();
                        let items = super::render::decks::collect_counters(&ds.snapshot, left);
                        let geoms = counter_geometries(&items);
                        let combined = CreateRectRgn(0, 0, 0, 0);
                        for (cx, cy, r, (bx, by, bw, bh)) in geoms {
                            let c_rgn = CreateEllipticRgn(
                                px(cx - r),
                                px(cy - r),
                                px(cx + r) + 1,
                                px(cy + r) + 1,
                            );
                            CombineRgn(combined, combined, c_rgn, RGN_OR);
                            let _ = DeleteObject(c_rgn);
                            let b_rgn = CreateRoundRectRgn(
                                px(bx),
                                px(by.max(0.0)),
                                px(bx + bw) + 1,
                                px(by + bh) + 1,
                                px(bh),
                                px(bh),
                            );
                            CombineRgn(combined, combined, b_rgn, RGN_OR);
                            let _ = DeleteObject(b_rgn);
                        }
                        combined
                    }
                    4 => {
                        let ds = self.data.borrow();
                        let opt = &ds.snapshot.table.options;
                        let hand = &ds.snapshot.opp_hand;
                        let n = hand.len();
                        let dip_w = w as f32 / scale;
                        let combined = CreateRectRgn(0, 0, 0, 0);
                        for (i, c) in hand.iter().enumerate() {
                            let has_sub = has_opp_info_circle(c);
                            let ((mcx, mcy), sub) = opp_hand_circle_centers(dip_w, i, n, has_sub);
                            let r = OPP_CIRCLE_R + 0.6;
                            if opt.show_opp_turn_draw {
                                let mr = CreateEllipticRgn(
                                    px(mcx - r),
                                    px(mcy - r),
                                    px(mcx + r) + 1,
                                    px(mcy + r) + 1,
                                );
                                CombineRgn(combined, combined, mr, RGN_OR);
                                let _ = DeleteObject(mr);
                            }
                            if let Some((scx, scy)) = sub {
                                let sr = CreateEllipticRgn(
                                    px(scx - r),
                                    px(scy - r),
                                    px(scx + r) + 1,
                                    px(scy + r) + 1,
                                );
                                CombineRgn(combined, combined, sr, RGN_OR);
                                let _ = DeleteObject(sr);
                                let mr_sub = 6.8_f32;
                                if (c.is_created && !c.is_coin) || c.drawn_by_effect {
                                    let bx = (scx + 8.6).min(dip_w - 6.7);
                                    let by = scy + 8.6;
                                    let br = CreateEllipticRgn(
                                        px(bx - mr_sub),
                                        px(by - mr_sub),
                                        px(bx + mr_sub) + 1,
                                        px(by + mr_sub) + 1,
                                    );
                                    CombineRgn(combined, combined, br, RGN_OR);
                                    let _ = DeleteObject(br);
                                }
                                if c.clue.forged || (opt.show_opp_seq_info && c.seq_index > 0) {
                                    let bx = (scx - 8.6).max(6.7);
                                    let by = scy + 8.6;
                                    let bl = CreateEllipticRgn(
                                        px(bx - mr_sub),
                                        px(by - mr_sub),
                                        px(bx + mr_sub) + 1,
                                        px(by + mr_sub) + 1,
                                    );
                                    CombineRgn(combined, combined, bl, RGN_OR);
                                    let _ = DeleteObject(bl);
                                }
                            }
                        }
                        combined
                    }
                    5 => {
                        let opening = key[4] as usize;
                        let combined = CreateRectRgn(0, 0, 0, 0);
                        let count = opening.max(3);
                        for slot in 0..count {
                            let (x, bw) = crate::ui::render::badge_bounds(w as f32 / scale, slot, opening);
                            let part = CreateRoundRectRgn(
                                px(x),
                                0,
                                px(x + bw) + 1,
                                h + 1,
                                h,
                                h,
                            );
                            CombineRgn(combined, combined, part, RGN_OR);
                            let _ = DeleteObject(part);
                        }
                        combined
                    }
                    6 => {
                        let ds = self.data.borrow();
                        let pts = board_order_positions(&ds.snapshot, w as f32 / scale, h as f32 / scale);
                        let combined = CreateRectRgn(0, 0, 0, 0);
                        let r = BOARD_ORDER_R + 0.8;
                        for (cx, cy, _, _) in pts {
                            let part = CreateEllipticRgn(
                                px(cx - r),
                                px(cy - r),
                                px(cx + r) + 1,
                                px(cy + r) + 1,
                            );
                            CombineRgn(combined, combined, part, RGN_OR);
                            let _ = DeleteObject(part);
                        }
                        combined
                    }
                    7 => {
                        let ds = self.data.borrow();
                        let pills = max_resources_pills(&ds.snapshot);
                        let geoms = max_resources_geometries(&pills);
                        let combined = CreateRectRgn(0, 0, 0, 0);
                        for (x, y, pw, ph) in geoms {
                            let d = px(ph).max(8);
                            let part = CreateRoundRectRgn(
                                px(x),
                                px(y),
                                px(x + pw) + 1,
                                px(y + ph) + 1,
                                d,
                                d,
                            );
                            CombineRgn(combined, combined, part, RGN_OR);
                            let _ = DeleteObject(part);
                        }
                        combined
                    }
                    8 => {
                        let d = px(24.0).max(8);
                        CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d)
                    }
                    9 => {
                        let d = px(16.0).max(8);
                        CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d)
                    }
                    _ => HRGN::default(),
                }
            };
            if SetWindowRgn(self.hwnd, region, true) != 0 {
                self.region_key = Some(key);
            } else if !region.0.is_null() {
                let _ = DeleteObject(region);
            }
        }
    }

    pub fn set_bounds(&mut self, base: WindowRect, scale: f32, show: bool) {
        self.base_rect = base;
        let rect = if matches!(self.kind, OverlayKind::Badges | OverlayKind::Preview | OverlayKind::BoardOrder) {
            base
        } else if self.panel.minimized {
            super::tracker::shift_rect(base, self.min_drag_offset.0, self.min_drag_offset.1)
        } else {
            super::tracker::shift_rect(base, self.drag_offset.0, self.drag_offset.1)
        };
        self.set_scale(scale);
        let moved = rect != self.last_rect;
        if moved {
            self.last_rect = rect;
            unsafe {
                let mut flags = SWP_NOACTIVATE | SWP_NOZORDER;
                if show {
                    flags |= SWP_SHOWWINDOW;
                }
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOP,
                    rect.left,
                    rect.top,
                    rect.width().max(1),
                    rect.height().max(1),
                    flags,
                );
            }
            if let Some(ref rt) = self.target {
                unsafe {
                    let _ = rt.Resize(&D2D_SIZE_U {
                        width: rect.width().max(1) as u32,
                        height: rect.height().max(1) as u32,
                    });
                }
            }
        }
        self.update_region(rect, scale);
        let redraw = show && (moved || !self.visible);
        self.set_visible(show);
        if redraw {
            self.request_repaint();
        }
    }

    pub fn set_visible(&mut self, show: bool) {
        if show == self.visible {
            return;
        }
        self.visible = show;
        unsafe {
            let _ = ShowWindow(self.hwnd, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }

    /// 同步全局鼠标位置（仅在悬停行/按钮变化时重绘，避免无谓 CPU 开销）
    pub fn update_cursor(&mut self, screen_x: i32, screen_y: i32) {
        if !self.visible || self.last_click_through {
            if self.panel.cursor.take().is_some() {
                self.last_hover_sig = -1;
                self.request_repaint();
            }
            return;
        }
        let mut bounds = RECT::default();
        if unsafe { GetWindowRect(self.hwnd, &mut bounds) }.is_err() {
            return;
        }
        let inside = screen_x >= bounds.left
            && screen_x < bounds.right
            && screen_y >= bounds.top
            && screen_y < bounds.bottom;
        let next = inside.then(|| {
            (
                (screen_x - bounds.left) as f32 / self.scale,
                (screen_y - bounds.top) as f32 / self.scale,
            )
        });
        let sig = match next {
            None => -1,
            Some((x, y)) => {
                // 按 14px 纵网格 + 15px 横网格（按钮区）量化，避免每移动 1 像素重绘
                let gx = (x / 15.0).floor() as i64;
                let gy = (y / 10.0).floor() as i64;
                (gy << 16) ^ gx
            }
        };
        let was_copied = self.panel.copied_until.is_some();
        let copy_expired = was_copied && !self.panel.is_copied_active();
        if copy_expired {
            self.panel.copied_until = None;
        }
        self.panel.cursor = next;
        if sig != self.last_hover_sig || copy_expired {
            self.last_hover_sig = sig;
            self.request_repaint();
        }
    }

    pub fn follow_game(game: isize, overlays: &[&Self]) {
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindow, IsWindow, GW_HWNDPREV, SWP_NOOWNERZORDER,
        };
        let game = HWND(game as *mut _);
        if game.0.is_null() || !overlays.iter().any(|o| o.visible) {
            return;
        }
        unsafe {
            if !IsWindow(game).as_bool() {
                return;
            }
            let mut anchor = game;
            for ov in overlays.iter().copied().filter(|o| o.visible) {
                let previous = GetWindow(anchor, GW_HWNDPREV).unwrap_or_default();
                if previous != ov.hwnd {
                    let after = if previous.0.is_null()
                        || (GetWindowLongW(previous, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0
                    {
                        HWND_TOP
                    } else {
                        previous
                    };
                    let _ = SetWindowPos(
                        ov.hwnd,
                        after,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    );
                }
                anchor = ov.hwnd;
            }
        }
    }

    pub fn request_repaint(&mut self) {
        if self.visible && !self.hwnd.0.is_null() {
            self.paint();
            unsafe {
                let _ = ValidateRect(self.hwnd, None);
            }
        }
    }

    pub fn hovered_card(&self, x: i32, y: i32) -> Option<(&str, WindowRect)> {
        if !self.visible || self.hits.is_empty() {
            return None;
        }
        let mut bounds = RECT::default();
        unsafe {
            GetWindowRect(self.hwnd, &mut bounds).ok()?;
        }
        let dx = (x - bounds.left) as f32 / self.scale;
        let dy = (y - bounds.top) as f32 / self.scale;
        self.hits.iter().find_map(|hit| {
            let r = hit.rect;
            (dx >= r.left && dx < r.right && dy >= r.top && dy < r.bottom).then(|| {
                (
                    hit.id.as_str(),
                    WindowRect {
                        left: bounds.left + (r.left * self.scale) as i32,
                        top: bounds.top + (r.top * self.scale) as i32,
                        right: bounds.left + (r.right * self.scale) as i32,
                        bottom: bounds.top + (r.bottom * self.scale) as i32,
                    },
                )
            })
        })
    }

    fn post_cmd(&self, cmd: u32) {
        let raw = self.host_hwnd_raw.load(Ordering::Relaxed);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(HWND(raw as *mut _), WM_COMMAND, WPARAM(cmd as usize), LPARAM(0));
            }
        }
    }

    fn post_persist(&self) {
        let raw = self.host_hwnd_raw.load(Ordering::Relaxed);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(HWND(raw as *mut _), WM_APP_PERSIST_LAYOUT, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn is_in_secrets_close(&self, dip_x: f32, dip_y: f32, dip_w: f32) -> bool {
        dip_x >= dip_w - SECRETS_HEAD_H && dip_x <= dip_w && dip_y >= 0.0 && dip_y <= SECRETS_HEAD_H
    }

    fn is_in_secrets_min(&self, dip_x: f32, dip_y: f32, dip_w: f32) -> bool {
        dip_x >= dip_w - SECRETS_HEAD_H * 2.0
            && dip_x < dip_w - SECRETS_HEAD_H
            && dip_y >= 0.0
            && dip_y <= SECRETS_HEAD_H
    }

    fn is_in_bg_close(&self, dip_x: f32, dip_y: f32, dip_w: f32) -> bool {
        dip_x >= dip_w - 38.0 && dip_x <= dip_w - 6.0 && dip_y >= 5.0 && dip_y <= 37.0
    }

    fn paint(&mut self) {
        if self.target.is_none() {
            self.tile_bitmaps.clear();
            self.target = self.res.create_target(self.hwnd, self.scale).ok();
        }
        let Some(ref rt) = self.target else {
            return;
        };

        let size = unsafe { rt.GetSize() };
        let w = size.width.max(1.0);
        let h = size.height.max(1.0);

        let ds = self.data.borrow();
        let host = self.host_hwnd_raw.clone();
        self.hits.clear();
        self.panel.begin_draw();
        if matches!(self.kind, OverlayKind::Left | OverlayKind::Right) {
            self.panel.collection = Some(Rc::clone(&ds.collection));
        }
        if self.kind == OverlayKind::Right {
            self.panel.impact = ds
                .hovered
                .as_ref()
                .and_then(|view| view.impact.clone())
                .or_else(|| ds.board_impact.clone());
        }
        if self.kind == OverlayKind::Preview && self.tile_bitmaps.len() > 14 {
            if let Some(view) = &ds.hovered {
                self.tile_bitmaps.retain(|key, _| {
                    view.card.as_ref().is_some_and(|card| key == &card.id)
                        || view
                            .candidates
                            .iter()
                            .skip(view.start)
                            .take(crate::carddb::preview::VISIBLE)
                            .any(|c| &c.id == key)
                });
            }
        }
        let mut tile_renderer = TileRenderer {
            hits: &mut self.hits,
            panel: &mut self.panel,
            bitmaps: &mut self.tile_bitmaps,
            cache: &self.tile_cache,
            on_tile_loaded: Arc::new(move || {
                let raw = host.load(Ordering::Relaxed);
                if raw != 0 {
                    unsafe {
                        let _ = PostMessageW(HWND(raw as *mut _), WM_APP_REFRESH, WPARAM(0), LPARAM(0));
                    }
                }
            }),
        };

        let res = match self.kind {
            OverlayKind::Preview => match ds.hovered.as_ref() {
                Some(card) if card.counter.is_some() => {
                    let (left, slot) = card.counter.unwrap();
                    super::render::decks::counter_detail(rt, &self.res, &ds.snapshot, left, slot, w, h)
                }
                Some(card) => {
                    render_card_preview(rt, &self.res, &mut tile_renderer, card, w, h, ds.click_through)
                }
                None => Ok(()),
            },
            OverlayKind::Left => render_left_overlay(
                rt,
                &self.res,
                &mut tile_renderer,
                &ds.snapshot,
                w,
                h,
                ds.click_through,
            ),
            OverlayKind::Right => {
                render_right_overlay(rt, &self.res, &mut tile_renderer, &ds.snapshot, w, h)
            }
            OverlayKind::Badges => {
                render_badges(rt, &self.res, &mut tile_renderer, &ds.snapshot, &ds.advice, w, h)
            }
            OverlayKind::Secrets => render_secrets_helper(
                rt,
                &self.res,
                &mut tile_renderer,
                &ds.secret_cards,
                ds.snapshot.opp_secrets.len(),
                ds.snapshot.table.options.color_mana_cost,
                w,
                h,
            ),
            OverlayKind::Timer => render_turn_timer(rt, &self.res, &ds.snapshot, w, h),
            OverlayKind::MyCounters => render_counters(rt, &self.res, &mut tile_renderer, &ds.snapshot, false),
            OverlayKind::OppCounters => render_counters(rt, &self.res, &mut tile_renderer, &ds.snapshot, true),
            OverlayKind::BoardOrder => render_board_order(rt, &self.res, &ds.snapshot, w, h),
            OverlayKind::MaxResources => render_max_resources(rt, &self.res, &ds.snapshot),
            OverlayKind::Quests => render_quests_widget(rt, &self.res, &ds.snapshot, w, h),
            OverlayKind::ArenaSession => render_arena_session_widget(rt, &self.res, &ds.arena_session, w, h),
        };
        drop(ds);

        if res.is_err() {
            self.tile_bitmaps.clear();
            self.target = None;
        }
    }

    fn on_resize(&mut self, w: u32, h: u32) {
        if let Some(ref rt) = self.target {
            unsafe {
                let _ = rt.Resize(&D2D_SIZE_U {
                    width: w.max(1),
                    height: h.max(1),
                });
            }
        }
    }
}

impl Drop for OverlayWindow {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, CREATESTRUCTW, GWLP_USERDATA, WM_NCCREATE,
        WM_NCDESTROY,
    };

    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return LRESULT(1);
    }

    let ud_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowUserData;
    if ud_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            let w = (lparam.0 & 0xFFFF) as u32;
            let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
            let ov = &mut *(*ud_ptr).ptr;
            ov.on_resize(w, h);
            LRESULT(0)
        }
        WM_PAINT => {
            let ov = &mut *(*ud_ptr).ptr;
            ov.paint();
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        WM_EXITSIZEMOVE => {
            let ov = &mut *(*ud_ptr).ptr;
            if ov.kind.offset_key(ov.panel.minimized).is_some() {
                let mut rc = RECT::default();
                if GetWindowRect(hwnd, &mut rc).is_ok() {
                    let off = (rc.left - ov.base_rect.left, rc.top - ov.base_rect.top);
                    if ov.panel.minimized {
                        ov.min_drag_offset = off;
                    } else {
                        ov.drag_offset = off;
                    }
                    ov.last_rect = WindowRect {
                        left: rc.left,
                        top: rc.top,
                        right: rc.right,
                        bottom: rc.bottom,
                    };
                    ov.post_persist();
                }
            }
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let ov = &*(*ud_ptr).ptr;
            if ov.kind == OverlayKind::Preview && !ov.last_click_through {
                return LRESULT(HTCLIENT as isize);
            }
            if !ov.last_click_through {
                let mut rc = RECT::default();
                let _ = GetWindowRect(hwnd, &mut rc);
                let sx = (lparam.0 & 0xFFFF) as i16 as i32;
                let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let dx = (sx - rc.left) as f32 / ov.scale;
                let dy = (sy - rc.top) as f32 / ov.scale;
                let dw = (rc.right - rc.left).max(1) as f32 / ov.scale;
                let locked = ov.data.borrow().lock_widgets;
                let drag_hit = if locked { HTCLIENT } else { HTCAPTION } as isize;
                match ov.kind {
                    OverlayKind::Timer
                    | OverlayKind::MyCounters
                    | OverlayKind::OppCounters
                    | OverlayKind::MaxResources
                    | OverlayKind::Quests
                    | OverlayKind::ArenaSession => {
                        return LRESULT(drag_hit);
                    }
                    OverlayKind::Secrets => {
                        if ov.panel.minimized {
                            return LRESULT(HTCLIENT as isize);
                        }
                        if dy <= SECRETS_HEAD_H
                            && !ov.is_in_secrets_close(dx, dy, dw)
                            && !ov.is_in_secrets_min(dx, dy, dw)
                        {
                            return LRESULT(drag_hit);
                        }
                        return LRESULT(HTCLIENT as isize);
                    }
                    OverlayKind::Left | OverlayKind::Right => {
                        if ov.panel.minimized {
                            return LRESULT(HTCLIENT as isize);
                        }
                        let is_bg = ov.data.borrow().snapshot.mode == crate::gamestate::GameMode::Battlegrounds;
                        if is_bg {
                            if ov.is_in_bg_close(dx, dy, dw) {
                                return LRESULT(HTCLIENT as isize);
                            }
                            if dy <= 42.0 {
                                return LRESULT(drag_hit);
                            }
                        } else if dy <= super::render::theme::CONTROL_H && !ov.panel.hit_button(dx, dy) {
                            return LRESULT(drag_hit);
                        }
                        return LRESULT(HTCLIENT as isize);
                    }
                    _ => {}
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let ov = &mut *(*ud_ptr).ptr;
            let host = ov.host_hwnd_raw.load(Ordering::Relaxed);
            if host != 0
                && !ov.last_click_through
                && ((wparam.0 & 4) != 0 || shift_pressed())
                && ov.data.borrow().hovered.as_ref().is_some_and(|v| v.can_scroll())
            {
                let mut delta = (wparam.0 >> 16) as i16 as i32;
                if msg == WM_MOUSEHWHEEL {
                    delta = -delta;
                }
                let _ = PostMessageW(
                    HWND(host as *mut _),
                    WM_PREVIEW_SCROLL,
                    WPARAM(0),
                    LPARAM(delta as isize),
                );
                return LRESULT(0);
            }
            if !ov.last_click_through
                && msg == WM_MOUSEWHEEL
                && !shift_pressed()
                && matches!(ov.kind, OverlayKind::Left | OverlayKind::Right | OverlayKind::Secrets)
            {
                let delta = (wparam.0 >> 16) as i16 as i32;
                if ov.panel.scroll(delta) {
                    ov.request_repaint();
                    return LRESULT(0);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            let ov = &mut *(*ud_ptr).ptr;
            if ov.panel.minimized
                && !ov.last_click_through
                && matches!(ov.kind, OverlayKind::Left | OverlayKind::Right | OverlayKind::Secrets)
            {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                ov.min_drag_start = Some((x, y));
                let _ = SetCapture(hwnd);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            let ov = &mut *(*ud_ptr).ptr;
            if let Some((sx, sy)) = ov.min_drag_start {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if !ov.data.borrow().lock_widgets && ((x - sx).abs() > 5 || (y - sy).abs() > 5) {
                    ov.min_drag_start = None;
                    let _ = ReleaseCapture();
                    SendMessageW(hwnd, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM(0));
                    return LRESULT(0);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CAPTURECHANGED => {
            let ov = &mut *(*ud_ptr).ptr;
            ov.min_drag_start = None;
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONUP => {
            let ov = &mut *(*ud_ptr).ptr;
            if ov.min_drag_start.take().is_some() {
                let _ = ReleaseCapture();
                let cmd = match ov.kind {
                    OverlayKind::Left => CMD_RESTORE_LEFT,
                    OverlayKind::Right => CMD_RESTORE_RIGHT,
                    OverlayKind::Secrets => CMD_RESTORE_SECRETS,
                    _ => 0,
                };
                if cmd != 0 {
                    ov.post_cmd(cmd);
                }
                return LRESULT(0);
            }
            let dx = ((lparam.0 & 0xFFFF) as i16 as i32) as f32 / ov.scale;
            let dy = (((lparam.0 >> 16) & 0xFFFF) as i16 as i32) as f32 / ov.scale;
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let dw = (rc.right - rc.left).max(1) as f32 / ov.scale;

            if ov.kind == OverlayKind::Secrets {
                if ov.is_in_secrets_close(dx, dy, dw) {
                    ov.post_cmd(CMD_HIDE_SECRETS);
                } else if ov.is_in_secrets_min(dx, dy, dw) {
                    ov.post_cmd(CMD_MINIMIZE_SECRETS);
                }
                return LRESULT(0);
            }
            if matches!(ov.kind, OverlayKind::Left | OverlayKind::Right) && !ov.last_click_through {
                let is_bg = ov.data.borrow().snapshot.mode == crate::gamestate::GameMode::Battlegrounds;
                if is_bg {
                    if ov.is_in_bg_close(dx, dy, dw) {
                        ov.post_cmd(if ov.kind == OverlayKind::Left { CMD_HIDE_LEFT } else { CMD_HIDE_RIGHT });
                    }
                    return LRESULT(0);
                }
                if let Some(action) = ov.panel.click(dx, dy) {
                    let is_left = ov.kind == OverlayKind::Left;
                    match action {
                        PanelAction::Redraw => {
                            let host = ov.host_hwnd_raw.load(Ordering::Relaxed);
                            if host != 0 {
                                let _ = PostMessageW(HWND(host as *mut _), WM_APP_REFRESH, WPARAM(0), LPARAM(0));
                            }
                            ov.post_persist();
                        }
                        PanelAction::Settings => ov.post_cmd(CMD_OPEN_DASHBOARD),
                        PanelAction::ImportDeck => ov.post_cmd(CMD_OPEN_DECKS),
                        PanelAction::Minimize => {
                            ov.post_cmd(if is_left { CMD_MINIMIZE_LEFT } else { CMD_MINIMIZE_RIGHT });
                        }
                        PanelAction::Restore => {
                            ov.post_cmd(if is_left { CMD_RESTORE_LEFT } else { CMD_RESTORE_RIGHT });
                        }
                        PanelAction::Close => {
                            ov.post_cmd(if is_left { CMD_HIDE_LEFT } else { CMD_HIDE_RIGHT });
                        }
                        PanelAction::CopyDeck => {
                            ov.post_cmd(if is_left { CMD_COPY_LEFT } else { CMD_COPY_RIGHT });
                        }
                    }
                    return LRESULT(0);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = Box::from_raw(ud_ptr);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
