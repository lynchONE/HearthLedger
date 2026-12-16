use crate::ai::AiAdvice;
use crate::carddb::tiles::TileCache;
use crate::gamestate::GameSnapshot;
use crate::ui::render::{
    as_pcwstr, render_badges, render_card_preview, render_left_overlay, render_right_overlay, to_wide_null,
    CardHit, D2dResources, TileRenderer,
};
use crate::ui::tracker::WindowRect;
use crate::ui::tray::{CMD_HIDE_LEFT, CMD_HIDE_RIGHT, WM_APP_REFRESH};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Arc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U;
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap, ID2D1HwndRenderTarget};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE};
use windows::Win32::Graphics::Gdi::ValidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongW, GetWindowRect,
    PostMessageW, RegisterClassW, SetLayeredWindowAttributes, SetWindowLongW, SetWindowPos, ShowWindow,
    GWL_EXSTYLE, HTCAPTION, HTCLIENT, HWND_TOP, LWA_ALPHA, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WM_COMMAND, WM_ERASEBKGND, WM_LBUTTONUP,
    WM_NCHITTEST, WM_PAINT, WM_SIZE, WNDCLASSW, WS_CLIPCHILDREN, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayKind {
    Left,
    Right,
    Badges,
    Preview,
}

/// 渲染数据共享视图（UI 主线程单线程持有）
pub struct OverlayDataSource {
    pub snapshot: GameSnapshot,
    pub advice: AiAdvice,
    pub click_through: bool,
    pub hovered: Option<crate::carddb::preview::CardPreview>,
}

/// 单块原生 Win32 + Direct2D 高 DPI 自适应置顶悬浮窗（内置卡面原画 GPU 缓存与原生 `×` 关闭按钮）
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
    last_rect: WindowRect,
    last_alpha: u8,
    score_shape: Option<(i32, i32, u32, usize, usize)>,
    last_click_through: bool,
    hits: Vec<CardHit>,
    pub panel: super::render::decks::Panel,
}

struct WindowUserData {
    ptr: *mut OverlayWindow,
}

pub fn shift_pressed() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT};
    unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) < 0 }
}
pub const WM_PREVIEW_SCROLL: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 5;
const OVERLAY_CLASS_NAME: &str = "HearthLedgerDirect2DOverlayClass";

impl OverlayWindow {
    pub fn register_class() -> Result<(), String> {
        unsafe {
            let hinst = GetModuleHandleW(PCWSTR::null()).map_err(|e| format!("获取模块句柄失败: {}", e))?;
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
            last_rect: rect,
            last_alpha: 240,
            score_shape: None,
            last_click_through: click_through,
            hits: Vec::new(),
            panel: Default::default(),
        });

        unsafe {
            let hinst = GetModuleHandleW(PCWSTR::null()).map_err(|e| format!("获取模块句柄失败: {}", e))?;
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
                rect.width().max(160),
                rect.height().max(100),
                HWND::default(),
                None,
                hinst,
                Some(user_data as *const _),
            )
            .map_err(|e| format!("创建原生悬浮窗 {} 失败: {}", title, e))?;

            boxed.hwnd = hwnd;

            let corner_pref: u32 = 2;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner_pref as *const u32 as *const _,
                std::mem::size_of::<u32>() as u32,
            );

            boxed.set_opacity(opacity);
            boxed.target = boxed.res.create_target(hwnd, boxed.scale).ok();
        }

        Ok(boxed)
    }

    pub fn set_scale(&mut self, scale: f32) {
        let s = scale.clamp(0.85, 2.8);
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
        let alpha = (opacity.clamp(0.45, 1.0) * 255.0).round() as u8;
        if alpha == self.last_alpha && self.visible {
            return;
        }
        self.last_alpha = alpha;
        unsafe {
            let _ = SetLayeredWindowAttributes(self.hwnd, COLORREF(0), alpha, LWA_ALPHA);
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

    fn update_score_shape(&mut self, rect: WindowRect, scale: f32) {
        use windows::Win32::Graphics::Gdi::{
            CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, SetWindowRgn, HRGN, RGN_OR,
        };
        if self.kind != OverlayKind::Badges {
            return;
        }
        let (opening, slots, badges) = {
            let ds = self.data.borrow();
            let n = ds.snapshot.opening_count();
            (
                n,
                ds.snapshot.opponent_slots(),
                n > 0
                    || ds.snapshot.opponent_slots() > 0
                    || ds.snapshot.mode == crate::gamestate::GameMode::ArenaDraft,
            )
        };
        let key = badges.then_some((rect.width(), rect.height(), scale.to_bits(), opening, slots));
        if self.score_shape == key {
            return;
        }
        unsafe {
            // Win11 会在整个窗口矩形外画系统边线，即使各张牌的标签之间已裁空。
            use windows::Win32::Graphics::Dwm::{
                DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT, DWMWA_COLOR_NONE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
            };
            let border = if badges {
                DWMWA_COLOR_NONE
            } else {
                DWMWA_COLOR_DEFAULT
            };
            let corners = if badges { DWMWCP_DONOTROUND } else { DWMWCP_ROUND };
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_BORDER_COLOR,
                (&border as *const u32).cast(),
                std::mem::size_of_val(&border) as u32,
            );
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&corners as *const windows::Win32::Graphics::Dwm::DWM_WINDOW_CORNER_PREFERENCE).cast(),
                std::mem::size_of_val(&corners) as u32,
            );
            let region = if badges {
                let combined = CreateRectRgn(0, 0, 0, 0);
                let h = rect.height();
                let count = if slots > 0 { slots } else { opening.max(3) };
                for slot in 0..count {
                    if slots > 0 {
                        let r = crate::ui::render::opponent_bounds(rect.width() as f32 / scale, slot, slots);
                        let d = (18. * scale) as i32;
                        let part = CreateRoundRectRgn(
                            (r.left * scale).round() as i32,
                            (r.top * scale).round() as i32,
                            (r.right * scale).round() as i32 + 1,
                            (r.bottom * scale).round() as i32 + 1,
                            d,
                            d,
                        );
                        CombineRgn(combined, combined, part, RGN_OR);
                        let _ = DeleteObject(part);
                        continue;
                    }
                    let (x, w) = crate::ui::render::badge_bounds(rect.width() as f32 / scale, slot, opening);
                    let part = CreateRoundRectRgn(
                        (x * scale).round() as i32,
                        0,
                        ((x + w) * scale).round() as i32 + 1,
                        h + 1,
                        h,
                        h,
                    );
                    CombineRgn(combined, combined, part, RGN_OR);
                    let _ = DeleteObject(part);
                }
                combined
            } else {
                HRGN::default()
            };
            // 成功后区域由窗口管理器持有。
            if SetWindowRgn(self.hwnd, region, true) != 0 {
                self.score_shape = key;
            } else if badges {
                let _ = DeleteObject(region);
            }
        }
    }

    pub fn set_bounds(&mut self, rect: WindowRect, scale: f32, show: bool) {
        self.set_scale(scale);
        self.update_score_shape(rect, scale);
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
                    rect.width().max(160),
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

    // 从最靠近游戏的一层向上排列，只移动助手自己的窗口。
    // 前台切换时由 Windows 自然遮挡，不能把游戏本身或其他应用重新置顶。
    pub fn follow_game(game: isize, overlays: [&Self; 4]) {
        use windows::Win32::UI::WindowsAndMessaging::{GetWindow, IsWindow, GW_HWNDPREV, SWP_NOOWNERZORDER};
        let game = HWND(game as *mut _);
        if game.0.is_null() || !overlays.iter().any(|o| o.visible) {
            return;
        }
        unsafe {
            if !IsWindow(game).as_bool() {
                return;
            }
            let mut anchor = game;
            for ov in overlays.into_iter().filter(|o| o.visible) {
                let previous = GetWindow(anchor, GW_HWNDPREV).unwrap_or_default();
                if previous != ov.hwnd {
                    // 插到置顶窗口之后时显式使用普通窗口层的顶端。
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
            // Direct2D 分层窗口在后方程序繁忙时可能长时间收不到低优先级 WM_PAINT。
            self.paint();
            unsafe {
                let _ = ValidateRect(self.hwnd, None);
            }
        }
    }

    /// 使用实际窗口位置和绘制时记录的卡条范围，拖动、缩放和鼠标穿透均适用。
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

    fn is_in_close_button_client(&self, client_x: i32, client_y: i32) -> bool {
        if self.score_shape.is_some() {
            return false;
        }
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let w = (rc.right - rc.left).max(1) as f32;
        let dip_x = (client_x as f32) / self.scale;
        let dip_y = (client_y as f32) / self.scale;
        let dip_w = w / self.scale;
        dip_x >= dip_w - 38.0 && dip_x <= dip_w - 6.0 && dip_y >= 5.0 && dip_y <= 37.0
    }

    fn notify_close_self(&self) {
        let raw = self.host_hwnd_raw.load(Ordering::Relaxed);
        if raw == 0 {
            return;
        }
        let cmd = match self.kind {
            OverlayKind::Left => CMD_HIDE_LEFT,
            OverlayKind::Right => CMD_HIDE_RIGHT,
            OverlayKind::Badges => return,
            OverlayKind::Preview => return,
        };
        unsafe {
            let _ = PostMessageW(HWND(raw as *mut _), WM_COMMAND, WPARAM(cmd as usize), LPARAM(0));
        }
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
        if self.kind == OverlayKind::Right {
            self.panel.impact = ds.hovered.as_ref().and_then(|view| view.impact.clone());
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
            OverlayKind::Right => render_right_overlay(rt, &self.res, &mut tile_renderer, &ds.snapshot, w, h),
            OverlayKind::Badges => {
                render_badges(rt, &self.res, &mut tile_renderer, &ds.snapshot, &ds.advice, w, h)
            }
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

unsafe extern "system" fn overlay_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, CREATESTRUCTW, GWLP_USERDATA, WM_NCCREATE, WM_NCDESTROY,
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
        WM_NCHITTEST => {
            let ov = &*(*ud_ptr).ptr;
            if ov.kind == OverlayKind::Preview && !ov.last_click_through {
                return LRESULT(HTCLIENT as isize);
            }
            if !ov.last_click_through {
                let mut rc = RECT::default();
                let _ = GetWindowRect(hwnd, &mut rc);
                let screen_x = (lparam.0 & 0xFFFF) as i16 as i32;
                let screen_y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let local_x = screen_x - rc.left;
                let local_y = screen_y - rc.top;
                // 若鼠标位于右上角 × 关闭按钮区，返回 HTCLIENT 以便响应点击关闭！
                if ov.is_in_close_button_client(local_x, local_y) {
                    return LRESULT(HTCLIENT as isize);
                }
                let drag_h = (42.0 * ov.scale).round() as i32;
                if local_y >= 0 && local_y <= drag_h {
                    return LRESULT(HTCAPTION as isize);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_MOUSEWHEEL
        | windows::Win32::UI::WindowsAndMessaging::WM_MOUSEHWHEEL => {
            let ov = &mut *(*ud_ptr).ptr;
            let host = ov.host_hwnd_raw.load(Ordering::Relaxed);
            if host != 0
                && !ov.last_click_through
                && ((wparam.0 & 4) != 0 || shift_pressed())
                && ov.data.borrow().hovered.as_ref().is_some_and(|v| v.can_scroll())
            {
                let mut delta = (wparam.0 >> 16) as i16 as i32;
                if msg == windows::Win32::UI::WindowsAndMessaging::WM_MOUSEHWHEEL {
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
                && msg == windows::Win32::UI::WindowsAndMessaging::WM_MOUSEWHEEL
                && !shift_pressed()
            {
                let mut rc = RECT::default();
                if GetWindowRect(hwnd, &mut rc).is_ok() {
                    let y = ((lparam.0 >> 16) as i16 as i32 - rc.top) as f32 / ov.scale;
                    let delta = (wparam.0 >> 16) as i16 as i32;
                    if delta != 0 && ov.panel.interact(y, delta) {
                        ov.request_repaint();
                        return LRESULT(0);
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONUP => {
            let ov = &mut *(*ud_ptr).ptr;
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            if ov.kind != OverlayKind::Preview && ov.is_in_close_button_client(x, y) {
                ov.notify_close_self();
                return LRESULT(0);
            }
            if !ov.last_click_through && ov.panel.interact(y as f32 / ov.scale, 0) {
                let host = ov.host_hwnd_raw.load(Ordering::Relaxed);
                let _ = PostMessageW(HWND(host as *mut _), WM_APP_REFRESH, WPARAM(0), LPARAM(0));
                return LRESULT(0);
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
