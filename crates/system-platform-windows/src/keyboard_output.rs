//! Output only. No hooks, keyboard state sampling, or input recording.
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

pub fn foreground() -> usize {
    // SAFETY: No arguments. The borrowed window handle is used for equality only.
    unsafe { GetForegroundWindow().0 as usize }
}
/// Name of the foreground application's executable (lower case), if readable.
pub fn foreground_exe() -> Option<String> {
    use crate::raii::SafeHandle;
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    use windows::core::PWSTR;
    // SAFETY: No arguments. The borrowed window handle is only passed to the query below.
    let window = unsafe { GetForegroundWindow() };
    if window.0.is_null() {
        return None;
    }
    let mut pid = 0u32;
    // SAFETY: `window` is a window handle value and `pid` is a valid writable u32.
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    if pid == 0 {
        return None;
    }
    // SAFETY: Plain query-limited access request; the returned handle is owned below.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let handle = SafeHandle::new(handle).ok()?;
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` is writable for `len` UTF-16 units and `handle` stays open for the call.
    unsafe {
        QueryFullProcessImageNameW(
            handle.raw(),
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    }
    .ok()?;
    let path: std::path::PathBuf = std::ffi::OsString::from_wide(buf.get(..len as usize)?).into();
    Some(path.file_name()?.to_str()?.to_ascii_lowercase())
}
pub fn output_key(key: u16, down: bool) -> bool {
    let extended = matches!(key, 0x21..=0x28 | 0x2D | 0x2E);
    let mut flags = KEYBD_EVENT_FLAGS::default();
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    let event = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(key),
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    // SAFETY: One initialized keyboard event, correct ABI size, valid for the synchronous call.
    unsafe { SendInput(&[event], std::mem::size_of::<INPUT>() as i32) == 1 }
}
pub fn choose_program() -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    use windows::core::{PWSTR, w};
    let mut path = vec![0u16; 32768];
    let mut dlg = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: w!("Windows application\0*.exe\0"),
        lpstrFile: PWSTR(path.as_mut_ptr()),
        nMaxFile: path.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    // SAFETY: Double NUL terminated filter and writable UTF-16 buffer outlive the modal dialog.
    if !unsafe { GetOpenFileNameW(&mut dlg) }.as_bool() {
        return None;
    }
    let len = path.iter().position(|x| *x == 0)?;
    Some(std::ffi::OsString::from_wide(&path[..len]).into())
}
