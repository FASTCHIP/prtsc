//! Desktop integration. Only fixed event IDs go to the tray; never transmit a path or pixels.
use crate::{actions, config::Config, i18n::Locale};
use std::{io, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Notice {
    Saved = 1,
    Copied,
    Printed,
    SavedAndCopied,
    Failed,
    CopyFailed,
    FolderFailed,
    ShortcutBusy,
}
impl Notice {
    pub fn saved(copy: bool) -> Self {
        if copy {
            Self::SavedAndCopied
        } else {
            Self::Saved
        }
    }
    pub fn text(self, l: &Locale) -> &'static str {
        match self {
            Self::Saved => l.tr("Снимок сохранён", "Screenshot saved"),
            Self::ShortcutBusy => l.tr("Сочетание занято. Откройте в трее «Настройки» → «Горячие клавиши» и выберите другое.", "Shortcut unavailable. Open Settings → Hotkeys from the tray and choose another one."),
            Self::Copied => l.tr(
                "Снимок скопирован в буфер обмена",
                "Screenshot copied to the clipboard",
            ),
            Self::Printed => l.tr("Снимок отправлен на печать", "Screenshot sent to print"),
            Self::SavedAndCopied => l.tr(
                "Снимок сохранён и скопирован",
                "Screenshot saved and copied",
            ),
            Self::Failed => l.tr(
                "Не удалось обработать снимок",
                "Could not export screenshot",
            ),
            Self::CopyFailed => l.tr(
                "Снимок сохранён, но копирование не удалось",
                "Screenshot saved, but clipboard copy failed",
            ),
            Self::FolderFailed => l.tr(
                "Не удалось открыть папку снимков",
                "Could not open the screenshot folder",
            ),
        }
    }
    #[cfg(windows)]
    pub fn from_code(n: usize) -> Option<Self> {
        [
            Self::Saved,
            Self::Copied,
            Self::Printed,
            Self::SavedAndCopied,
            Self::Failed,
            Self::CopyFailed,
            Self::FolderFailed,
            Self::ShortcutBusy,
        ]
        .into_iter()
        .find(|notice| *notice as usize == n)
    }
}

pub fn notify(cfg: &Config, l: &Locale, notice: Notice) {
    if !cfg.general.system_notifications {
        return;
    }
    #[cfg(windows)]
    {
        let _ = l;
        crate::tray::post_notice(notice);
    }
    #[cfg(target_os = "linux")]
    {
        let mut cmd = std::process::Command::new("notify-send");
        cmd.args([
            "--app-name=prtsc",
            "--icon=prtsc",
            "--expire-time=3000",
            "prtsc",
            notice.text(l),
        ]);
        if let Err(e) = launch(&mut cmd) {
            eprintln!("notify-send: {e}");
        }
    }
}

#[cfg(target_os = "linux")]
fn launch(command: &mut std::process::Command) -> io::Result<()> {
    use std::process::Stdio;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

pub fn open_folder(path: &Path) -> io::Result<()> {
    if !actions::acceptable_dir(path) {
        return Err(io::Error::other("Invalid local folder"));
    }
    std::fs::create_dir_all(path)?;
    if !path.is_dir() {
        return Err(io::Error::other("Not a folder"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        let dir: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let verb: Vec<u16> = "open".encode_utf16().chain([0]).collect();
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                dir.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        } as isize;
        if result <= 32 {
            return Err(io::Error::other(format!("ShellExecuteW: {result}")));
        }
        Ok(())
    }
    #[cfg(target_os = "linux")]
    launch(std::process::Command::new("xdg-open").arg(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_user_content_in_notifications() {
        let l = Locale::load("ru").unwrap();
        assert_eq!(Notice::saved(false), Notice::Saved);
        assert_eq!(Notice::saved(true), Notice::SavedAndCopied);
        for n in [
            Notice::Saved,
            Notice::Copied,
            Notice::Printed,
            Notice::SavedAndCopied,
            Notice::Failed,
            Notice::CopyFailed,
            Notice::FolderFailed,
            Notice::ShortcutBusy,
        ] {
            assert!(!n.text(&l).contains(['/', '\\', ':']));
            #[cfg(windows)]
            assert_eq!(Some(n), Notice::from_code(n as usize));
        }
        #[cfg(windows)]
        assert_eq!(None, Notice::from_code(usize::MAX));
    }
    #[test]
    fn explicit_shares_and_relative_folders_rejected() {
        for n in [".", "relative", "//host/share", r"\\host\share"] {
            assert!(open_folder(Path::new(n)).is_err());
        }
    }
}
