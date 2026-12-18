/// 屏幕矩形坐标（物理像素）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WindowRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl WindowRect {
    pub fn width(&self) -> i32 {
        (self.right - self.left).max(0)
    }
    pub fn height(&self) -> i32 {
        (self.bottom - self.top).max(0)
    }
}

/// 探测到的《炉石传说》窗口状态
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HearthstoneWindow {
    pub handle: isize,
    pub rect: WindowRect,
    pub client: WindowRect,
    pub is_foreground: bool,
    pub is_minimized: bool,
}

/// 自适应排版结果（包含三块悬浮窗的物理坐标及 Direct2D 统一缩放倍率）
#[derive(Debug, Clone, Copy)]
pub struct OverlayLayout {
    pub left: WindowRect,
    pub right: WindowRect,
    pub badges: WindowRect,
    pub scale: f32,
}

/// 查找正在运行的《炉石传说》客户端窗口（兼容中文国服“炉石传说”与外服“Hearthstone”）
#[cfg(windows)]
pub fn find_hearthstone_window() -> Option<HearthstoneWindow> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetForegroundWindow, GetWindowRect, IsIconic, IsWindowVisible,
    };

    let candidates: &[(&str, &str)] = &[("UnityWndClass", "炉石传说"), ("UnityWndClass", "Hearthstone")];

    unsafe {
        let mut hwnd = HWND::default();
        for &(cls, title) in candidates {
            let cls_w: Vec<u16> = cls.encode_utf16().chain(std::iter::once(0)).collect();
            let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
            if let Ok(found) = FindWindowW(PCWSTR(cls_w.as_ptr()), PCWSTR(title_w.as_ptr())) {
                if !found.0.is_null() {
                    hwnd = found;
                    break;
                }
            }
        }
        if hwnd.0.is_null() {
            for title in ["炉石传说", "Hearthstone"] {
                let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
                if let Ok(found) = FindWindowW(PCWSTR::null(), PCWSTR(title_w.as_ptr())) {
                    if !found.0.is_null() {
                        hwnd = found;
                        break;
                    }
                }
            }
        }
        if hwnd.0.is_null() || !IsWindowVisible(hwnd).as_bool() {
            return None;
        }

        let is_minimized = IsIconic(hwnd).as_bool();
        let mut rc = RECT::default();
        let dwm_ok = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rc as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
        .is_ok();
        if !dwm_ok && GetWindowRect(hwnd, &mut rc).is_err() {
            return None;
        }

        let mut client = RECT::default();
        let mut origin = windows::Win32::Foundation::POINT::default();
        let client = if windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut client).is_ok()
            && windows::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut origin).as_bool()
        {
            WindowRect {
                left: origin.x,
                top: origin.y,
                right: origin.x + client.right,
                bottom: origin.y + client.bottom,
            }
        } else {
            WindowRect {
                left: rc.left,
                top: rc.top,
                right: rc.right,
                bottom: rc.bottom,
            }
        };
        let fg = GetForegroundWindow();
        Some(HearthstoneWindow {
            handle: hwnd.0 as isize,
            client,
            rect: WindowRect {
                left: rc.left,
                top: rc.top,
                right: rc.right,
                bottom: rc.bottom,
            },
            is_foreground: fg == hwnd,
            is_minimized,
        })
    }
}

#[cfg(not(windows))]
pub fn find_hearthstone_window() -> Option<HearthstoneWindow> {
    None
}

/// 通过正在运行的《炉石传说》窗口进程查询其实际安装目录（仅查询可执行文件路径，绝不读取内存）
#[cfg(windows)]
pub fn hearthstone_process() -> Option<(std::path::PathBuf, std::time::SystemTime)> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, HWND};
    use windows::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};

    let candidates: &[(&str, &str)] = &[("UnityWndClass", "炉石传说"), ("UnityWndClass", "Hearthstone")];

    unsafe {
        let mut hwnd = HWND::default();
        for &(cls, title) in candidates {
            let cls_w: Vec<u16> = cls.encode_utf16().chain(std::iter::once(0)).collect();
            let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
            if let Ok(found) = FindWindowW(PCWSTR(cls_w.as_ptr()), PCWSTR(title_w.as_ptr())) {
                if !found.0.is_null() {
                    hwnd = found;
                    break;
                }
            }
        }
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return None;
        };
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let mut start = windows::Win32::Foundation::FILETIME::default();
        let times = GetProcessTimes(
            handle,
            &mut start,
            &mut Default::default(),
            &mut Default::default(),
            &mut Default::default(),
        );
        let _ = CloseHandle(handle);
        times.ok()?;
        let ticks = ((start.dwHighDateTime as u64) << 32) | start.dwLowDateTime as u64;
        let started =
            std::time::UNIX_EPOCH + std::time::Duration::from_micros(ticks / 10 - 11_644_473_600_000_000);
        if !ok || len == 0 {
            return None;
        }
        let exe_path = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len as usize]));
        exe_path.parent().map(|p| (p.to_path_buf(), started))
    }
}

#[cfg(not(windows))]
pub fn hearthstone_process() -> Option<(std::path::PathBuf, std::time::SystemTime)> {
    None
}

/// 获取当前系统/主显示器 DPI（如 96=100%, 120=125%, 144=150%, 168=175%, 192=200%）
#[cfg(windows)]
pub fn system_dpi() -> u32 {
    use windows::Win32::UI::HiDpi::GetDpiForSystem;
    unsafe { GetDpiForSystem().max(96) }
}

#[cfg(not(windows))]
pub fn system_dpi() -> u32 {
    96
}

/// 获取主显示器可用工作区（不含任务栏，物理像素）
#[cfg(windows)]
pub fn primary_work_area() -> WindowRect {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };

    unsafe {
        let mut rc = RECT::default();
        if SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rc as *mut RECT as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
        {
            return WindowRect {
                left: rc.left,
                top: rc.top,
                right: rc.right,
                bottom: rc.bottom,
            };
        }
    }
    WindowRect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    }
}

#[cfg(not(windows))]
pub fn primary_work_area() -> WindowRect {
    WindowRect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    }
}

/// 跟随游戏所在显示器，支持副屏在主屏左侧时的负坐标。
pub fn monitor_work_area(rect: WindowRect) -> WindowRect {
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    let bounds = windows::Win32::Foundation::RECT {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    };
    unsafe {
        let monitor = MonitorFromRect(&bounds, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let rc = info.rcWork;
            return WindowRect {
                left: rc.left,
                top: rc.top,
                right: rc.right,
                bottom: rc.bottom,
            };
        }
    }
    primary_work_area()
}

/// 根据屏幕分辨率与 Windows DPI 自动计算最舒适的界面视觉缩放倍率
pub fn compute_adaptive_scale(base: WindowRect, user_scale: f32) -> f32 {
    let dpi_scale = (system_dpi() as f32) / 96.0;
    // 兼顾高分辨率 2K/4K 屏幕（哪怕用户把系统缩放调低，文字也保持清晰易读）
    let res_scale = ((base.height().max(720) as f32) / 1080.0) * 0.94;
    let auto_scale = dpi_scale.max(res_scale).clamp(1.0, 2.4);
    (auto_scale * user_scale.clamp(0.8, 1.6)).clamp(0.85, 2.8)
}

/// 对手手牌在顶部呈扇形展开。横向间距随牌数减小，按客户区高度缩放。
pub fn opponent_layout(client: WindowRect, n: usize) -> (WindowRect, f32) {
    let h = client.height() as f32;
    let scale = (h / 1050.).clamp(0.85, 2.8);
    let center = client.left + client.width() / 2 - (0.045 * h).round() as i32;
    let span = (h * (0.111 * n as f32).min(0.354)).min(client.width() as f32 * 0.78);
    let half = (span / 2.).round() as i32;
    let top = client.top + (h * 0.029).round() as i32;
    (
        WindowRect {
            left: center - half,
            right: center + half,
            top,
            bottom: top + (scale * 90.).round() as i32,
        },
        scale,
    )
}

/// 牌面位置以游戏客户区的高度为基准，独立于两侧记牌器的缩放。
pub fn opening_layout(client: WindowRect, n: usize) -> (WindowRect, f32) {
    let height = client.height() as f32;
    let center = client.left + client.width() / 2;
    let pitch = height * if n == 4 { 0.29 } else { 0.36 };
    let span = (pitch * n as f32).min(client.width() as f32 * 0.96);
    let scale = (height / 1050.).clamp(0.85, 2.8);
    let top = client.top + (height * 0.716).round() as i32;
    let half = (span / 2.).round() as i32;
    (
        WindowRect {
            left: center - half,
            right: center + half,
            top,
            bottom: top + (scale * 48.).round() as i32,
        },
        scale,
    )
}

/// 计算左右记牌器与卡牌下方标签的初始布局
#[allow(clippy::too_many_arguments)]
pub fn compute_overlay_layout(
    hs: Option<HearthstoneWindow>,
    auto_dock: bool,
    left_dip_w: i32,
    right_dip_w: i32,
    badges_dip_h: i32,
    user_scale: f32,
    avoid_friends: bool,
) -> OverlayLayout {
    let work = hs
        .filter(|h| auto_dock && !h.is_minimized)
        .map(|h| monitor_work_area(h.rect))
        .unwrap_or_else(primary_work_area);
    let base = if auto_dock {
        if let Some(h) = hs {
            if !h.is_minimized && h.rect.width() >= 640 && h.rect.height() >= 480 {
                h.rect
            } else {
                work
            }
        } else {
            work
        }
    } else {
        work
    };

    let scale = compute_adaptive_scale(base, user_scale).min((work.height() as f32 / 490.0).max(0.85));
    let px = |dip: i32| -> i32 { ((dip as f32) * scale).round() as i32 };

    // 按当前分辨率限制侧栏最大占比（不超过基准宽度的 21%），支持 Firestone 默认 227 DIP 宽度
    let max_side_px = ((base.width() as f32) * 0.21).round() as i32;
    let min_side_px = px(200);
    let left_w = px(left_dip_w).clamp(min_side_px.min(max_side_px), max_side_px.max(min_side_px));
    let right_w = px(right_dip_w).clamp(min_side_px.min(max_side_px), max_side_px.max(min_side_px));

    let margin = px(8);
    // 对齐 Firestone 默认纵坐标：右侧偏高(top≈10)、左侧略低(top≈42)
    let right_top = (base.top + px(14)).clamp(work.top + margin, work.bottom - px(420));
    let left_top = (base.top + px(46)).clamp(work.top + margin, work.bottom - px(420));
    let side_bottom = (base.bottom - px(24)).clamp(left_top + px(380), work.bottom - margin);
    let friends_pad = if avoid_friends {
        ((base.height() as f32) * 0.065).round() as i32
    } else {
        0
    };
    let left_bottom = (side_bottom - friends_pad).max(left_top + px(300));

    let left_x = if base.left - left_w - margin >= work.left {
        base.left - left_w - margin
    } else {
        base.left + margin
    };
    let right_x = if base.right + right_w + margin <= work.right {
        base.right + margin
    } else {
        (base.right - right_w - margin).max(work.left + left_w + px(16))
    };

    let left = WindowRect {
        left: left_x,
        top: left_top,
        right: left_x + left_w,
        bottom: left_bottom,
    };
    let right = WindowRect {
        left: right_x,
        top: right_top,
        right: right_x + right_w,
        bottom: side_bottom,
    };

    // 无游戏窗口时的演示布局
    let avail_left = left.right + px(16);
    let avail_right = right.left - px(16);
    let avail_w = (avail_right - avail_left).max(px(460));
    let badges_w = px(840).min(avail_w);
    let badges_h = px(badges_dip_h).min(((base.height() as f32) * 0.34) as i32);
    let badges_x = (base.left + (base.width() - badges_w) / 2).clamp(
        work.left + margin,
        (work.right - badges_w - margin).max(work.left),
    );
    let badges_y = (base.top + base.height() * 7 / 10).min(work.bottom - badges_h);

    let badges = WindowRect {
        left: badges_x,
        top: badges_y,
        right: badges_x + badges_w,
        bottom: badges_y + badges_h,
    };

    OverlayLayout {
        left,
        right,
        badges,
        scale,
    }
}

/// 记牌器最小化为 Firestone 风格的 56×56 圆形悬浮徽标
pub fn minimized_rect(anchor: WindowRect, left: bool, scale: f32) -> WindowRect {
    let size = (56.0 * scale).round() as i32;
    let x = if left { anchor.left } else { anchor.right - size };
    let y = anchor.top + (6.0 * scale).round() as i32;
    WindowRect {
        left: x,
        top: y,
        right: x + size,
        bottom: y + size,
    }
}

/// 独立奥秘助手浮窗默认位置（对齐 Firestone：居中偏右上方，避开对手手牌）
pub fn secrets_layout(hs: Option<HearthstoneWindow>, right_bar: WindowRect, scale: f32, content_dip_h: f32) -> WindowRect {
    let base = hs.filter(|h| !h.is_minimized).map(|h| h.client).unwrap_or_else(primary_work_area);
    let w = (227.0 * scale).round() as i32;
    let h = (content_dip_h.clamp(56.0, 260.0) * scale).round() as i32;
    let margin = (12.0 * scale).round() as i32;
    let x = (base.left + (base.width() as f32 * 0.56) as i32)
        .min(right_bar.left - w - margin)
        .max(base.left + margin);
    let y = base.top + (base.height() as f32 * 0.055) as i32;
    WindowRect {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

/// 独立回合计时器浮窗默认位置（对齐 Firestone：右侧中部偏左）
pub fn timer_layout(hs: Option<HearthstoneWindow>, right_bar: WindowRect, scale: f32) -> WindowRect {
    let base = hs.filter(|h| !h.is_minimized).map(|h| h.client).unwrap_or_else(primary_work_area);
    let w = (164.0 * scale).round() as i32;
    let h = (92.0 * scale).round() as i32;
    let margin = (12.0 * scale).round() as i32;
    let x = (right_bar.left - w - margin).max(base.left + margin);
    let y = base.top + (base.height() - h) / 2;
    WindowRect {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

/// 独立圆形计数器默认位置（我方位于右下角英雄/牌库旁，对手位于左上角英雄/对手栏旁）
pub fn counters_layout(
    hs: Option<HearthstoneWindow>,
    left_bar: WindowRect,
    right_bar: WindowRect,
    scale: f32,
    is_opp: bool,
    dip_w: f32,
    dip_h: f32,
) -> WindowRect {
    let base = hs.filter(|h| !h.is_minimized).map(|h| h.client).unwrap_or_else(primary_work_area);
    let w = (dip_w.max(60.0) * scale).round() as i32;
    let h = (dip_h.max(64.0) * scale).round() as i32;
    let margin = (14.0 * scale).round() as i32;
    let (x, y) = if is_opp {
        let x = (left_bar.right + margin).max(base.left + margin);
        let y = base.top + (base.height() as f32 * 0.14) as i32;
        (x, y)
    } else {
        let x = (right_bar.left - w - margin).max(base.left + margin);
        let y = base.top + (base.height() as f32 * 0.72) as i32;
        (x, y)
    };
    WindowRect {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

pub fn shift_rect(rect: WindowRect, dx: i32, dy: i32) -> WindowRect {
    WindowRect {
        left: rect.left + dx,
        top: rect.top + dy,
        right: rect.right + dx,
        bottom: rect.bottom + dy,
    }
}

/// 奥秘助手最小化为 48×48 圆形 `?` 徽标
pub fn secrets_minimized_rect(anchor: WindowRect, scale: f32) -> WindowRect {
    let size = (crate::ui::render::theme::SECRETS_MIN_SIZE * scale).round() as i32;
    WindowRect {
        left: anchor.right - size,
        top: anchor.top,
        right: anchor.right,
        bottom: anchor.top + size,
    }
}

/// 战场入场顺序角标覆盖层（直接对齐游戏客户区，与分辨率无关）
pub fn board_order_layout(hs: Option<HearthstoneWindow>) -> Option<(WindowRect, f32)> {
    let h = hs.filter(|w| !w.is_minimized && w.client.width() >= 640 && w.client.height() >= 480)?;
    let scale = (h.client.height() as f32 / 1050.0).clamp(0.85, 2.8);
    Some((h.client, scale))
}

/// 局内发现/抉择 3 选 1 候选下方标签位置
pub fn discover_layout(client: WindowRect, n: usize) -> (WindowRect, f32) {
    let height = client.height() as f32;
    let center = client.left + client.width() / 2;
    let pitch = height * if n >= 4 { 0.26 } else { 0.30 };
    let span = (pitch * n as f32).min(client.width() as f32 * 0.90);
    let scale = (height / 1050.0).clamp(0.85, 2.8);
    let top = client.top + (height * 0.655).round() as i32;
    let half = (span / 2.0).round() as i32;
    (
        WindowRect {
            left: center - half,
            right: center + half,
            top,
            bottom: top + (scale * 42.0).round() as i32,
        },
        scale,
    )
}

/// 非标准资源上限角标默认位置（计时器上方居中偏右）
pub fn max_resources_layout(
    hs: Option<HearthstoneWindow>,
    right_bar: WindowRect,
    scale: f32,
    dip_w: f32,
    dip_h: f32,
) -> WindowRect {
    let base = hs.filter(|h| !h.is_minimized).map(|h| h.client).unwrap_or_else(primary_work_area);
    let w = (dip_w.max(84.0) * scale).round() as i32;
    let h = (dip_h.max(26.0) * scale).round() as i32;
    let margin = (12.0 * scale).round() as i32;
    let x = (right_bar.left - w - margin).max(base.left + margin);
    let y = base.top + (base.height() as f32 * 0.39) as i32;
    WindowRect {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

/// 独立任务进度浮窗默认位置（左上角对手栏右侧）
pub fn quests_layout(
    hs: Option<HearthstoneWindow>,
    left_bar: WindowRect,
    scale: f32,
    dip_w: f32,
    dip_h: f32,
) -> WindowRect {
    let base = hs.filter(|h| !h.is_minimized).map(|h| h.client).unwrap_or_else(primary_work_area);
    let w = (dip_w * scale).round() as i32;
    let h = (dip_h * scale).round() as i32;
    let margin = (12.0 * scale).round() as i32;
    let x = (left_bar.right + margin).min(base.right - w - margin).max(base.left + margin);
    let y = base.top + (base.height() as f32 * 0.28) as i32;
    WindowRect { left: x, top: y, right: x + w, bottom: y + h }
}

/// 竞技场当前轮次战绩浮窗默认位置（右侧记牌器左上方）
pub fn arena_session_layout(
    hs: Option<HearthstoneWindow>,
    right_bar: WindowRect,
    scale: f32,
    dip_w: f32,
    dip_h: f32,
) -> WindowRect {
    let base = hs.filter(|h| !h.is_minimized).map(|h| h.client).unwrap_or_else(primary_work_area);
    let w = (dip_w * scale).round() as i32;
    let h = (dip_h * scale).round() as i32;
    let margin = (12.0 * scale).round() as i32;
    let x = (right_bar.left - w - margin).max(base.left + margin);
    let y = base.top + (base.height() as f32 * 0.06) as i32;
    WindowRect { left: x, top: y, right: x + w, bottom: y + h }
}

/// 零内存读取方案：将炉石客户区底部手牌扇形坐标映射到 `my_hand[0..n]` 槽位索引
pub fn player_hand_slot_at(client: WindowRect, n: usize, cursor_x: i32, cursor_y: i32) -> Option<usize> {
    if n == 0 || client.width() < 640 || client.height() < 480 {
        return None;
    }
    let h = client.height() as f32;
    let cy = (cursor_y - client.top) as f32;
    // 炉石我方手牌位于客户区底部 84%~100%（悬停抬起略高，取 83.5%~100%）
    if cy < h * 0.835 || cy > h {
        return None;
    }
    let cx = (cursor_x - client.left) as f32;
    let center = client.width() as f32 * 0.5 - 0.036 * h;
    let span = (h * (0.118 * n as f32).min(0.49)).min(client.width() as f32 * 0.68);
    let left = center - span * 0.5;
    if cx < left || cx >= left + span {
        return None;
    }
    let slot = (((cx - left) / span) * n as f32).floor() as usize;
    (slot < n).then_some(slot)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_hand_hover_maps_bottom_fan() {
        let client = WindowRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        assert_eq!(player_hand_slot_at(client, 5, 920, 500), None);
        assert_eq!(player_hand_slot_at(client, 0, 920, 1020), None);
        let mid = player_hand_slot_at(client, 5, 920, 1020);
        assert_eq!(mid, Some(2));
        assert!(player_hand_slot_at(client, 5, 700, 1020).is_some_and(|i| i < 2));
        assert!(player_hand_slot_at(client, 5, 1140, 1020).is_some_and(|i| i > 2));
    }
}
