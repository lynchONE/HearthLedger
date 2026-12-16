use windows::core::PCWSTR;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, LoadImageW, HICON, IMAGE_ICON, LR_SHARED, SM_CXICON, SM_CXSMICON,
};

// 对应 assets/hearthledger.rc 中的图标组。共享句柄由 Windows 管理。
const APP_ICON: PCWSTR = PCWSTR(1 as *const u16);

pub fn load(small: bool) -> Result<HICON, String> {
    unsafe {
        let module = GetModuleHandleW(PCWSTR::null()).map_err(|e| e.to_string())?;
        let size = GetSystemMetrics(if small { SM_CXSMICON } else { SM_CXICON });
        LoadImageW(module, APP_ICON, IMAGE_ICON, size, size, LR_SHARED)
            .map(|handle| HICON(handle.0))
            .map_err(|e| format!("加载 HearthLedger 图标失败: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_loads_both_icon_sizes_from_the_executable() {
        for small in [false, true] {
            let icon = load(small).unwrap();
            assert!(!icon.0.is_null());
        }
    }
}
