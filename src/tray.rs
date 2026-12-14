//! Shared shortcuts and resident-process lifecycle. No raw keyboard hooks.
use crate::config::{Config, Hotkeys};
use std::{
    fs, io,
    process::{Child, Command},
};
#[cfg(windows)]
#[path = "tray_win.rs"]
mod platform;
#[cfg(target_os = "linux")]
#[path = "tray_linux.rs"]
mod platform;
#[cfg(windows)]
pub use platform::post_notice;
pub use platform::{run, set_autostart, unavailable};

pub fn parse_hotkey(s: &str) -> Option<(u32, u32)> {
    let mut mods = 0;
    let mut key = None;
    for token in s.split('+') {
        let t = token.trim().to_ascii_uppercase();
        let m = match t.as_str() {
            "ALT" => 1,
            "CTRL" | "CONTROL" => 2,
            "SHIFT" => 4,
            "META" | "WIN" => 8,
            _ => 0,
        };
        if m != 0 {
            if mods & m != 0 || key.is_some() {
                return None;
            }
            mods |= m;
            continue;
        }
        if key.is_some() {
            return None;
        }
        key = Some(match t.as_str() {
            "PRTSC" | "PRTSCR" | "PRINT" | "PRINTSCREEN" | "PRINT SCREEN" | "PRINTSCREN" => 0x2c,
            "SPACE" => 32,
            "PAGEUP" | "PGUP" => 33,
            "PAGEDOWN" | "PGDN" => 34,
            "END" => 35,
            "HOME" => 36,
            "LEFT" => 37,
            "UP" => 38,
            "RIGHT" => 39,
            "DOWN" => 40,
            "INSERT" | "INS" => 45,
            "DELETE" | "DEL" => 46,
            _ if t.len() == 1 && t.as_bytes()[0].is_ascii_alphanumeric() => t.as_bytes()[0] as u32,
            _ => {
                let n = t.strip_prefix('F')?.parse::<u32>().ok()?;
                if !(1..=24).contains(&n) || n == 12 {
                    return None;
                }
                0x6f + n
            }
        });
    }
    let key = key?;
    if mods & 11 == 0 && key < 0x70 && key != 0x2c {
        return None;
    }
    Some((mods, key))
}
pub fn label(text: &str) -> String {
    text.split('+')
        .map(|s| {
            if s.eq_ignore_ascii_case("print") {
                "PrtSc"
            } else {
                s
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}
pub fn entries(h: &Hotkeys) -> [(&str, bool); 3] {
    [
        (&h.main, h.main_enabled),
        (&h.save_fullscreen, h.save_fullscreen_enabled),
        (&h.copy_fullscreen, h.copy_fullscreen_enabled),
    ]
}
pub fn validate(h: &Hotkeys) -> Result<(), bool> {
    let mut seen = Vec::new();
    for (s, on) in entries(h) {
        if on {
            let k = parse_hotkey(s).ok_or(false)?;
            if seen.contains(&k) {
                return Err(true);
            }
            seen.push(k);
        }
    }
    Ok(())
}
/// An advisory lock exists only during explicit key assignment. A crash releases it.
pub fn record_lock() -> io::Result<std::fs::File> {
    let dir = Config::config_dir();
    fs::create_dir_all(&dir)?;
    let f = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("shortcut.lock"))?;
    f.try_lock().map_err(io::Error::from)?;
    Ok(f)
}
#[derive(Default)]
struct Children {
    #[cfg(target_os = "linux")]
    failure_mask: u8,
    capture: Option<Child>,
    options: Option<Child>,
    about: Option<Child>,
    folder: Option<Child>,
}
impl Children {
    fn reap(&mut self) {
        for c in [
            &mut self.capture,
            &mut self.options,
            &mut self.about,
            &mut self.folder,
        ] {
            if let Some(child) = c {
                match child.try_wait() {
                    Ok(Some(code)) => {
                        if !code.success() {
                            eprintln!("prtsc: {code}");
                        }
                        *c = None;
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        *c = None;
                    }
                    _ => {}
                }
            }
        }
    }
    fn launch(&mut self, id: usize) -> io::Result<()> {
        self.reap();
        let arg = [
            "--shot",
            "--fullscreen",
            "--copy-fullscreen",
            "options",
            "about",
            "open-folder",
        ][id];
        if id < 3 && self.options.is_some() && record_lock().is_err() {
            return Ok(());
        }
        let slot = match id {
            3 => &mut self.options,
            4 => &mut self.about,
            5 => &mut self.folder,
            _ => &mut self.capture,
        };
        if slot.is_none() {
            let mut command = Command::new(std::env::current_exe()?);
            #[cfg(target_os = "linux")]
            if id == 3 {
                command.env("PRTSC_HOTKEY_STATUS", self.failure_mask.to_string());
            }
            *slot = Some(command.arg(arg).spawn()?);
        }
        Ok(())
    }
}
fn reload(before: &mut Option<std::time::SystemTime>) -> Option<Config> {
    let now = fs::metadata(Config::path()).ok()?.modified().ok()?;
    if Some(now) == *before {
        return None;
    }
    let cfg = Config::load().ok()?;
    validate(&cfg.hotkeys).ok()?;
    *before = Some(now);
    Some(cfg)
}
