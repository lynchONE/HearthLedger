use crate::ui::render::{as_pcwstr, to_wide_null};
use crate::ui::tracker::{compute_adaptive_scale, primary_work_area};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2Controller,
};
use webview2_com::{
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::CreateSolidBrush;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, IsWindowVisible,
    RegisterClassExW, SetForegroundWindow, ShowWindow, SW_SHOW, WM_CLOSE, WM_DESTROY, WM_SIZE,
    WNDCLASSEXW, WS_CLIPCHILDREN, WS_OVERLAPPEDWINDOW,
};

const DASHBOARD_CLASS: &str = "HearthLedgerModernWebView2DashboardClass";

struct DashInner {
    hwnd: HWND,
    controller: Option<ICoreWebView2Controller>,
    base_url: String,
    url: String,
    cache_dir: PathBuf,
}

/// 按需创建主控面板，关闭后释放 WebView2。
pub struct DashboardManager {
    inner: Rc<RefCell<DashInner>>,
}

struct DashUserData {
    inner: Rc<RefCell<DashInner>>,
}

impl DashboardManager {
    pub fn register_class() -> Result<(), String> {
        unsafe {
            let hinst =
                GetModuleHandleW(PCWSTR::null()).map_err(|e| format!("获取模块句柄失败: {}", e))?;
            let cls = to_wide_null(DASHBOARD_CLASS);
            // 深色背景画刷，避免 WebView2 初始化瞬间白屏闪烁
            let dark_brush = CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x001A0E09));
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(dashboard_wnd_proc),
                hIcon: super::icon::load(false)?,
                hIconSm: super::icon::load(true)?,
                hInstance: hinst.into(),
                hbrBackground: dark_brush,
                lpszClassName: as_pcwstr(&cls),
                ..Default::default()
            };
            if RegisterClassExW(&wc) == 0 {
                return Err(format!(
                    "主控面板注册失败: {}",
                    windows::core::Error::from_win32()
                ));
            }
            Ok(())
        }
    }

    pub fn new(api_port: u16, data_dir: &str) -> Self {
        let base_url = format!("http://127.0.0.1:{}/", api_port);
        Self {
            inner: Rc::new(RefCell::new(DashInner {
                hwnd: HWND::default(),
                controller: None,
                url: base_url.clone(),
                base_url,
                cache_dir: PathBuf::from(data_dir).join("webview2_cache"),
            })),
        }
    }

    pub fn open_tab(&self, tab: &str) {
        let target = {
            let mut inner = self.inner.borrow_mut();
            let u = format!("{}#{}", inner.base_url, tab);
            inner.url.clone_from(&u);
            u
        };
        let existing_hwnd = self.inner.borrow().hwnd;
        if !existing_hwnd.0.is_null() {
            unsafe {
                let _ = ShowWindow(existing_hwnd, SW_SHOW);
                if let Some(controller) = &self.inner.borrow().controller {
                    let _ = controller.SetIsVisible(true);
                    if let Ok(wv) = controller.CoreWebView2() {
                        let url_w = to_wide_null(&target);
                        let _ = wv.Navigate(as_pcwstr(&url_w));
                    }
                }
                let _ = SetForegroundWindow(existing_hwnd);
            }
            return;
        }
        self.open();
    }

    pub fn open(&self) {
        let existing_hwnd = self.inner.borrow().hwnd;
        if !existing_hwnd.0.is_null() {
            unsafe {
                let _ = ShowWindow(existing_hwnd, SW_SHOW);
                if let Some(controller) = &self.inner.borrow().controller {
                    let _ = controller.SetIsVisible(true);
                }
                let _ = SetForegroundWindow(existing_hwnd);
            }
            return;
        }

        let work = primary_work_area();
        let scale = compute_adaptive_scale(work, 1.0);
        let win_w = ((1120.0 * scale).round() as i32)
            .min(work.width() - 80)
            .max(860);
        let win_h = ((740.0 * scale).round() as i32)
            .min(work.height() - 80)
            .max(600);
        let win_x = work.left + (work.width() - win_w) / 2;
        let win_y = work.top + (work.height() - win_h) / 2;

        unsafe {
            let Ok(hinst) = GetModuleHandleW(PCWSTR::null()) else {
                return;
            };
            let cls = to_wide_null(DASHBOARD_CLASS);
            let title = to_wide_null("HearthLedger · 炉石传说记牌助手");
            let ud = Box::into_raw(Box::new(DashUserData {
                inner: Rc::clone(&self.inner),
            }));

            let Ok(hwnd) = CreateWindowExW(
                Default::default(),
                as_pcwstr(&cls),
                as_pcwstr(&title),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                win_x,
                win_y,
                win_w,
                win_h,
                HWND::default(),
                None,
                hinst,
                Some(ud as *const _),
            ) else {
                let _ = Box::from_raw(ud);
                return;
            };

            self.inner.borrow_mut().hwnd = hwnd;

            // 启用 Windows 10/11 原生深色标题栏，整体风格高度统一
            let dark_mode: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_mode as *const i32 as *const _,
                std::mem::size_of::<i32>() as u32,
            );

            let _ = ShowWindow(hwnd, SW_SHOW);
            // 从隐藏启动的托盘进程首次打开面板时，Windows 可能沿用启动器的 SW_HIDE。
            if !IsWindowVisible(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
            let _ = SetForegroundWindow(hwnd);

            self.init_webview2(hwnd);
        }
    }

    fn init_webview2(&self, hwnd: HWND) {
        let inner_env = Rc::clone(&self.inner);
        let cache_dir = self.inner.borrow().cache_dir.clone();
        let _ = std::fs::create_dir_all(&cache_dir);
        let cache_w = to_wide_null(&cache_dir.to_string_lossy());

        unsafe {
            let env_handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
                move |res, env_opt| {
                    if res.is_err() {
                        return Ok(());
                    }
                    let Some(env) = env_opt else {
                        return Ok(());
                    };
                    // 若窗口在异步初始化完成前已被用户关闭，直接放弃创建
                    if inner_env.borrow().hwnd != hwnd {
                        return Ok(());
                    }
                    let inner_ctrl = Rc::clone(&inner_env);
                    let ctrl_handler = CreateCoreWebView2ControllerCompletedHandler::create(
                        Box::new(move |res2, ctrl_opt| {
                            if res2.is_err() {
                                return Ok(());
                            }
                            let Some(ctrl) = ctrl_opt else {
                                return Ok(());
                            };
                            if inner_ctrl.borrow().hwnd != hwnd {
                                let _ = ctrl.Close();
                                return Ok(());
                            }
                            let mut rc = RECT::default();
                            let _ = GetClientRect(hwnd, &mut rc);
                            let _ = ctrl.SetBounds(rc);
                            let _ = ctrl.SetIsVisible(IsWindowVisible(hwnd).as_bool());

                            if let Ok(wv) = ctrl.CoreWebView2() {
                                if let Ok(settings) = wv.Settings() {
                                    let _ = settings.SetAreDefaultContextMenusEnabled(false);
                                    let _ = settings.SetIsStatusBarEnabled(false);
                                    let _ = settings.SetAreDevToolsEnabled(false);
                                }
                                let url_w = to_wide_null(&inner_ctrl.borrow().url);
                                let _ = wv.Navigate(as_pcwstr(&url_w));
                            }
                            inner_ctrl.borrow_mut().controller = Some(ctrl);
                            Ok(())
                        }),
                    );
                    let _ = env.CreateCoreWebView2Controller(hwnd, &ctrl_handler);
                    Ok(())
                },
            ));

            let _ = CreateCoreWebView2EnvironmentWithOptions(
                PCWSTR::null(),
                as_pcwstr(&cache_w),
                None,
                &env_handler,
            );
        }
    }

    pub fn close_if_open(&self) {
        let hwnd = self.inner.borrow().hwnd;
        if !hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

impl Drop for DashboardManager {
    fn drop(&mut self) {
        self.close_if_open();
    }
}

unsafe extern "system" fn dashboard_wnd_proc(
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
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let ud_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DashUserData;
    if ud_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    match msg {
        WM_SIZE => {
            let inner = (*ud_ptr).inner.borrow();
            if let Some(ref ctrl) = inner.controller {
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let _ = ctrl.SetBounds(rc);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            // 彻底销毁主控窗口与 WebView2 进程，释放全部控制面板内存，仅保留低占用原生悬浮窗
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            let mut inner = (*ud_ptr).inner.borrow_mut();
            if let Some(ctrl) = inner.controller.take() {
                let _ = ctrl.Close();
            }
            if inner.hwnd == hwnd {
                inner.hwnd = HWND::default();
            }
            LRESULT(0)
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = Box::from_raw(ud_ptr);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
