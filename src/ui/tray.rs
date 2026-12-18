use crate::ui::render::{as_pcwstr, to_wide_null};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, SetForegroundWindow, TrackPopupMenu,
    MF_SEPARATOR, MF_STRING, TPM_BOTTOMALIGN, TPM_LEFTALIGN, WM_APP,
};

pub const WM_APP_TRAY: u32 = WM_APP + 1;
pub const WM_APP_REFRESH: u32 = WM_APP + 2;
pub const WM_APP_LAYOUT: u32 = WM_APP + 3;

// 全局快捷键 ID
pub const HK_TOGGLE_OVERLAYS: i32 = 1001; // Ctrl+Shift+H
pub const HK_TOGGLE_CLICK_THROUGH: i32 = 1002; // Ctrl+Shift+T
pub const HK_TRIGGER_OCR: i32 = 1004; // Ctrl+Shift+S
pub const HK_OPEN_DASHBOARD: i32 = 1005; // Ctrl+Shift+D
pub const HK_TOGGLE_FRIENDS_AVOID: i32 = 1006; // Ctrl+Shift+F

// 托盘右键菜单与悬浮窗关闭按钮命令 ID
pub const CMD_OPEN_DASHBOARD: u32 = 2001;
pub const CMD_OPEN_DECKS: u32 = 2040;
pub const CMD_MINIMIZE_SECRETS: u32 = 2041;
pub const CMD_RESTORE_SECRETS: u32 = 2042;
pub const CMD_RESET_POSITIONS: u32 = 2043;
pub const CMD_TOGGLE_OVERLAYS: u32 = 2002;
pub const CMD_TOGGLE_CLICK_THROUGH: u32 = 2003;
pub const CMD_TRIGGER_OCR: u32 = 2004;
pub const CMD_TOGGLE_LEFT: u32 = 2006;
pub const CMD_TOGGLE_RIGHT: u32 = 2007;
pub const CMD_TOGGLE_DRAFT: u32 = 2008;
pub const CMD_HIDE_LEFT: u32 = 2031;
pub const CMD_HIDE_RIGHT: u32 = 2032;
pub const CMD_MINIMIZE_LEFT: u32 = 2033;
pub const CMD_MINIMIZE_RIGHT: u32 = 2034;
pub const CMD_RESTORE_LEFT: u32 = 2035;
pub const CMD_RESTORE_RIGHT: u32 = 2036;
pub const CMD_COPY_LEFT: u32 = 2037;
pub const CMD_COPY_RIGHT: u32 = 2038;
pub const CMD_HIDE_SECRETS: u32 = 2039;
pub const CMD_TOGGLE_MULLIGAN: u32 = 2009;
pub const CMD_DEMO_CONSTRUCTED: u32 = 2010;
pub const CMD_DEMO_ARENA: u32 = 2011;
pub const CMD_DEMO_BG: u32 = 2012;
pub const CMD_EXIT_DEMO: u32 = 2013;
pub const CMD_SETUP_LOG_CONFIG: u32 = 2020;
pub const CMD_SYNC_CARDS: u32 = 2021;
pub const CMD_EXIT: u32 = 2099;

/// 注册 Windows 系统托盘图标
pub fn add_tray_icon(hwnd: HWND) -> Result<(), String> {
    unsafe {
        let icon = super::icon::load(true)?;

        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_APP_TRAY,
            hIcon: icon,
            ..Default::default()
        };

        let tip = "HearthLedger · 炉石记牌器（双击打开面板 / 右键菜单）";
        for (dst, src) in nid.szTip.iter_mut().zip(tip.encode_utf16()) {
            *dst = src;
        }

        if !Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
            return Err("创建 Windows 系统托盘图标失败".to_string());
        }
        Ok(())
    }
}

/// 移除 Windows 系统托盘图标
pub fn remove_tray_icon(hwnd: HWND) {
    unsafe {
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

/// 弹出托盘中文右键菜单（支持单独开关左窗、右窗与卡牌下方提示）
pub fn show_tray_menu(
    hwnd: HWND,
    overlays_visible: bool,
    click_through: bool,
    show_left: bool,
    show_right: bool,
    show_draft_scores: bool,
    show_mulligan: bool,
    is_demo: bool,
) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };

        let add_item = |id: u32, label: &str| {
            let w = to_wide_null(label);
            let _ = AppendMenuW(menu, MF_STRING, id as usize, as_pcwstr(&w));
        };
        let add_sep = || {
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, windows::core::PCWSTR::null());
        };

        add_item(CMD_OPEN_DASHBOARD, "打开主控工作台与设置 (Ctrl+Shift+D)");
        add_sep();
        add_item(
            CMD_TOGGLE_LEFT,
            if show_left { "✓ 左侧对手/情报窗（点击关闭）" } else { "  左侧对手/情报窗（点击开启）" },
        );
        add_item(
            CMD_TOGGLE_RIGHT,
            if show_right { "✓ 右侧记牌器/套牌窗（点击关闭）" } else { "  右侧记牌器/套牌窗（点击开启）" },
        );
        add_item(
            CMD_TOGGLE_DRAFT,
            if show_draft_scores { "✓ 竞技场选牌选取率" } else { "  竞技场选牌选取率" },
        );
        add_item(
            CMD_TOGGLE_MULLIGAN,
            if show_mulligan { "✓ 起手留牌建议" } else { "  起手留牌建议" },
        );
        add_item(
            CMD_TOGGLE_OVERLAYS,
            if overlays_visible {
                "一键隐藏全部悬浮窗 (Ctrl+Shift+H)"
            } else {
                "恢复显示悬浮窗 (Ctrl+Shift+H)"
            },
        );
        add_item(
            CMD_TOGGLE_CLICK_THROUGH,
            if click_through {
                "✓ 鼠标穿透已开启（点击关闭）"
            } else {
                "  开启鼠标穿透 (Ctrl+Shift+T)"
            },
        );
        add_item(CMD_RESET_POSITIONS, "重置所有浮窗位置");
        add_sep();
        add_item(CMD_TRIGGER_OCR, "竞技场离线 OCR 识卡 (Ctrl+Shift+S)");
        add_sep();
        if is_demo {
            add_item(CMD_EXIT_DEMO, "退出演示模式，恢复真实对局监听");
        }
        add_item(CMD_DEMO_CONSTRUCTED, "预览演示：实战记牌");
        add_item(CMD_DEMO_ARENA, "预览演示：竞技场 3 选 1 选取率");
        add_item(CMD_DEMO_BG, "预览演示：酒馆战棋对手快照");
        add_sep();
        add_item(CMD_SETUP_LOG_CONFIG, "一键配置炉石 log.config");
        add_item(CMD_SYNC_CARDS, "同步最新中文全量卡牌库");
        add_sep();
        add_item(CMD_EXIT, "退出 HearthLedger");

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(menu, TPM_LEFTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, None);
        let _ = DestroyMenu(menu);
    }
}

/// 注册 5 组全局快捷键
pub fn register_global_hotkeys(hwnd: HWND) {
    let mods: HOT_KEY_MODIFIERS = MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT;
    unsafe {
        let _ = RegisterHotKey(hwnd, HK_TOGGLE_OVERLAYS, mods, 'H' as u32);
        let _ = RegisterHotKey(hwnd, HK_TOGGLE_CLICK_THROUGH, mods, 'T' as u32);
        let _ = RegisterHotKey(hwnd, HK_TRIGGER_OCR, mods, 'S' as u32);
        let _ = RegisterHotKey(hwnd, HK_OPEN_DASHBOARD, mods, 'D' as u32);
        let _ = RegisterHotKey(hwnd, HK_TOGGLE_FRIENDS_AVOID, mods, 'F' as u32);
    }
}

/// 退出前释放全局快捷键
pub fn unregister_global_hotkeys(hwnd: HWND) {
    unsafe {
        for id in [
            HK_TOGGLE_OVERLAYS,
            HK_TOGGLE_CLICK_THROUGH,
            HK_TRIGGER_OCR,
            HK_OPEN_DASHBOARD,
            HK_TOGGLE_FRIENDS_AVOID,
        ] {
            let _ = UnregisterHotKey(hwnd, id);
        }
    }
}
