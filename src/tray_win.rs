use super::*;
use crate::i18n::Locale;
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, HWND, POINT},
    System::{LibraryLoader::GetModuleHandleW, Registry::*},
    UI::{
        Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT},
        Shell::{
            Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
            NOTIFYICONDATAW,
        },
        WindowsAndMessaging::*,
    },
};
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
const CALLBACK: u32 = WM_APP + 10;
const ACTION: u32 = WM_APP + 11;
const RESTORE: u32 = WM_APP + 12;
const NOTICE: u32 = WM_APP + 13;
const TRAY_TITLE: &str = concat!("prtsc.Tray.", env!("CARGO_PKG_VERSION"));

// No strings/pointers are accepted from other processes, only known event IDs.
pub fn post_notice(notice: crate::desktop::Notice) {
    unsafe {
        let h = FindWindowW(wide("prtsc.Tray").as_ptr(), wide(TRAY_TITLE).as_ptr());
        if !h.is_null() {
            PostMessageW(h, NOTICE, notice as usize, 0);
        }
    }
}
fn balloon(h: HWND, loc: &Locale, notice: crate::desktop::Notice) {
    use crate::desktop::Notice;
    use windows_sys::Win32::UI::Shell::{
        NIF_INFO, NIIF_INFO, NIIF_NOSOUND, NIIF_RESPECT_QUIET_TIME, NIIF_WARNING,
    };
    let style = match notice {
        Notice::Failed | Notice::CopyFailed | Notice::FolderFailed | Notice::ShortcutBusy => {
            NIIF_WARNING
        }
        _ => NIIF_INFO,
    };
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: h,
        uID: 1,
        uFlags: NIF_INFO,
        dwInfoFlags: style | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME,
        ..unsafe { std::mem::zeroed() }
    };
    for (field, text) in [
        (&mut data.szInfoTitle[..], "prtsc"),
        (&mut data.szInfo[..], notice.text(loc)),
    ] {
        let max = field.len() - 1;
        for (dst, unit) in field.iter_mut().take(max).zip(text.encode_utf16()) {
            *dst = unit;
        }
    }
    unsafe {
        Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}
static TASKBAR: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
unsafe extern "system" fn wndproc(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    if msg == CALLBACK {
        PostMessageW(h, ACTION, w, l);
        return 0;
    }
    if msg != 0 && msg == TASKBAR.load(std::sync::atomic::Ordering::Relaxed) {
        PostMessageW(h, RESTORE, 0, 0);
        return 0;
    }
    if msg == WM_DESTROY {
        PostQuitMessage(0);
        return 0;
    }
    DefWindowProcW(h, msg, w, l)
}
// No IPC pointers: expose a bit mask on the hidden tray window for Options.
pub fn unavailable(hk: &Hotkeys) -> Vec<String> {
    let hwnd = unsafe { FindWindowW(wide("prtsc.Tray").as_ptr(), std::ptr::null()) };
    let mask = if hwnd.is_null() {
        0
    } else {
        unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) }
    };
    entries(hk)
        .into_iter()
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
        .map(|(_, (s, _))| s.to_owned())
        .collect()
}
fn configure(h: HWND, cfg: &Config, nid: &mut NOTIFYICONDATAW, l: &Locale) {
    let mut mask = 0;
    let mut failed = Vec::new();
    for id in 1..=3 {
        unsafe {
            UnregisterHotKey(h, id);
        }
    }
    for (i, (s, on)) in entries(&cfg.hotkeys).into_iter().enumerate() {
        if on
            && !parse_hotkey(s).is_some_and(|(m, k)| unsafe {
                RegisterHotKey(h, i as i32 + 1, m | MOD_NOREPEAT, k) != 0
            })
        {
            failed.push(label(s));
            mask |= 1 << i;
        }
    }
    unsafe {
        SetWindowLongPtrW(h, GWLP_USERDATA, mask);
    }
    update_tip(cfg, nid, l, &failed);
}
fn update_tip(cfg: &Config, nid: &mut NOTIFYICONDATAW, l: &Locale, failed: &[String]) {
    let msg = if !failed.is_empty() {
        format!(
            "{}: {}",
            l.tr("Клавиша занята", "Shortcut unavailable"),
            failed.join(", ")
        )
    } else if cfg.hotkeys.main_enabled {
        format!(
            "{} · {}",
            l.t("screenshot_app.take_screenshot"),
            label(&cfg.hotkeys.main)
        )
    } else {
        l.t("screenshot_app.take_screenshot")
    };
    nid.szTip.fill(0);
    for (dst, src) in nid
        .szTip
        .iter_mut()
        .take(127)
        .zip(format!("prtsc — {msg}").encode_utf16())
    {
        *dst = src;
    }
    if !failed.is_empty() {
        eprintln!("{msg}");
    }
}
fn menu(h: HWND, l: &Locale) -> i32 {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return 0;
        }
        for (id, text) in [
            (1, l.t("screenshot_app.take_screenshot")),
            (
                7,
                l.tr("Открыть папку снимков", "Open screenshot folder")
                    .to_owned(),
            ),
            (4, l.t("screenshot_app.options")),
            (6, crate::about::title(l).to_owned()),
            (5, l.t("screenshot_app.exit")),
        ] {
            if id == 5 {
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            }
            AppendMenuW(menu, MF_STRING, id, wide(&text).as_ptr());
        }
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(h);
        let result = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            pt.x,
            pt.y,
            0,
            h,
            std::ptr::null(),
        );
        PostMessageW(h, WM_NULL, 0, 0);
        DestroyMenu(menu);
        result
    }
}
pub fn run(cfg: Config, mut loc: Locale) -> Result<(), String> {
    unsafe {
        let class = wide("prtsc.Tray");
        let inst = GetModuleHandleW(std::ptr::null());
        TASKBAR.store(
            RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            std::sync::atomic::Ordering::Relaxed,
        );
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: inst,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        if RegisterClassExW(&wc) == 0 {
            return Err(io::Error::last_os_error().to_string());
        }
        let h = CreateWindowExW(
            0,
            class.as_ptr(),
            wide(TRAY_TITLE).as_ptr(),
            0,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            inst,
            std::ptr::null(),
        );
        if h.is_null() {
            return Err(io::Error::last_os_error().to_string());
        }
        // Resource 1 is the multi-resolution .ico emitted by winres. LR_SHARED: no DestroyIcon.
        let icon = LoadImageW(
            inst,
            std::ptr::without_provenance(1),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_SHARED,
        );
        if icon.is_null() {
            DestroyWindow(h);
            return Err("Tray icon resource unavailable".into());
        }
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: h,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: CALLBACK,
            hIcon: icon,
            ..std::mem::zeroed()
        };
        let mut modified = fs::metadata(Config::path()).and_then(|m| m.modified()).ok();
        let mut registered = cfg.hotkeys.clone();
        configure(h, &cfg, &mut nid, &loc);
        if Shell_NotifyIconW(NIM_ADD, &nid) == 0 {
            DestroyWindow(h);
            return Err("Tray icon registration failed".into());
        }
        let mut last_mask = GetWindowLongPtrW(h, GWLP_USERDATA);
        if last_mask != 0 && cfg.general.system_notifications {
            balloon(h, &loc, crate::desktop::Notice::ShortcutBusy);
        }
        let mut children = Children::default();
        let mut msg = std::mem::zeroed();
        if SetTimer(h, 1, 750, None) == 0 {
            Shell_NotifyIconW(NIM_DELETE, &nid);
            DestroyWindow(h);
            return Err("SetTimer failed".into());
        }
        let result = loop {
            let got = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
            if got == 0 {
                break Ok(());
            }
            if got < 0 {
                break Err(io::Error::last_os_error().to_string());
            }
            let id = match msg.message {
                WM_TIMER => {
                    children.reap();
                    if let Some(c) = reload(&mut modified) {
                        if let Some(lang) = Locale::load(&c.effective_language()) {
                            loc = lang;
                        }
                        if registered != c.hotkeys {
                            configure(h, &c, &mut nid, &loc);
                            registered = c.hotkeys.clone();
                        } else {
                            let failed: Vec<_> = entries(&registered)
                                .into_iter()
                                .enumerate()
                                .filter(|(i, _)| last_mask & (1 << i) != 0)
                                .map(|(_, (s, _))| label(s))
                                .collect();
                            update_tip(&c, &mut nid, &loc, &failed);
                        }
                        Shell_NotifyIconW(NIM_MODIFY, &nid);
                        let mask = GetWindowLongPtrW(h, GWLP_USERDATA);
                        if mask != 0 && mask != last_mask && c.general.system_notifications {
                            balloon(h, &loc, crate::desktop::Notice::ShortcutBusy);
                        }
                        last_mask = mask;
                    }
                    continue;
                }
                WM_HOTKEY => {
                    if record_lock().is_err() {
                        continue;
                    }
                    msg.wParam as i32
                }
                ACTION => match msg.lParam as u32 {
                    WM_LBUTTONUP => 1,
                    WM_RBUTTONUP | WM_CONTEXTMENU => menu(h, &loc),
                    _ => 0,
                },
                NOTICE => {
                    if let Some(notice) = crate::desktop::Notice::from_code(msg.wParam) {
                        balloon(h, &loc, notice);
                    }
                    continue;
                }
                RESTORE => {
                    Shell_NotifyIconW(NIM_ADD, &nid);
                    continue;
                }
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                    continue;
                }
            };
            if id == 5 {
                break Ok(());
            }
            if (1..=4).contains(&id) || (6..=7).contains(&id) {
                let slot = if id >= 6 { id - 2 } else { id - 1 };
                if let Err(e) = children.launch(slot as usize) {
                    eprintln!("{e}");
                }
            }
        };
        KillTimer(h, 1);
        for id in 1..=3 {
            UnregisterHotKey(h, id);
        }
        Shell_NotifyIconW(NIM_DELETE, &nid);
        DestroyWindow(h);
        result
    }
}
pub fn set_autostart(enabled: bool) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let exe = std::env::current_exe()?;
    let v: Vec<_> = [34u16]
        .into_iter()
        .chain(exe.as_os_str().encode_wide())
        .chain([34, 0])
        .collect();
    unsafe {
        let mut k = std::ptr::null_mut();
        let path = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let name = wide("prtsc");
        let r = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            path.as_ptr(),
            0,
            std::ptr::null(),
            0,
            KEY_SET_VALUE,
            std::ptr::null(),
            &mut k,
            std::ptr::null_mut(),
        );
        if r != 0 {
            return Err(io::Error::from_raw_os_error(r as i32));
        }
        let rc = if enabled {
            RegSetValueExW(
                k,
                name.as_ptr(),
                0,
                REG_SZ,
                v.as_ptr().cast(),
                (v.len() * 2) as u32,
            )
        } else {
            RegDeleteValueW(k, name.as_ptr())
        };
        RegCloseKey(k);
        if rc != 0 && (enabled || rc != ERROR_FILE_NOT_FOUND) {
            return Err(io::Error::from_raw_os_error(rc as i32));
        }
        Ok(())
    }
}
