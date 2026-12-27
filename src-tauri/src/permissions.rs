use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::null_mut;
use windows_sys::Win32::{
    Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY},
    System::Threading::{OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION},
};

pub const MISMATCH: &str = "LCU_ADMIN_REQUIRED";

fn elevated(pid: u32) -> Option<bool> {
    // Query only the elevation flag. OwnedHandle closes both handles on every exit.
    unsafe {
        let raw = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if raw.is_null() {
            return None;
        }
        let process = OwnedHandle::from_raw_handle(raw);
        let mut raw_token = null_mut();
        if OpenProcessToken(process.as_raw_handle(), TOKEN_QUERY, &mut raw_token) == 0 {
            return None;
        }
        let token = OwnedHandle::from_raw_handle(raw_token);
        let mut flag = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut size = 0;
        let ok = GetTokenInformation(
            token.as_raw_handle(),
            TokenElevation,
            std::ptr::addr_of_mut!(flag).cast(),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        );
        (ok != 0).then_some(flag.TokenIsElevated != 0)
    }
}

pub fn mismatch(pid: u32) -> bool {
    elevated(std::process::id()) == Some(false) && elevated(pid) == Some(true)
}

#[tauri::command]
pub fn restart_for_client(app: tauri::AppHandle) -> Result<(), String> {
    use std::{os::windows::ffi::OsStrExt, ptr::null};
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    // Never load a Vite development server in an elevated WebView.
    if cfg!(debug_assertions) {
        return Err("开发模式不支持管理员重启，请使用正式版 EXE。".into());
    }
    if !matches!(crate::lcu::connect(), Err(ref e) if e == MISMATCH) {
        return Err("客户端状态已变化，请重新读取。".into());
    }
    let exe = std::env::current_exe().map_err(|_| "无法定位本程序")?;
    let path: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
    let verb: Vec<u16> = "runas".encode_utf16().chain([0]).collect();
    // Fixed executable, no arguments from the WebView. Windows prompts for consent.
    let status = unsafe {
        ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            path.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if status <= 32 {
        return Err("未获得 Windows 授权或启动失败，已保留当前窗口。".into());
    }
    app.exit(0);
    Ok(())
}

#[test]
fn can_query_own_elevation() {
    assert!(elevated(std::process::id()).is_some());
    assert!(!mismatch(std::process::id()));
}
