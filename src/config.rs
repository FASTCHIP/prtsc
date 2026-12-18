//! TOML config in the user config directory (cross-platform, offline).

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    /// "" = follow system locale
    pub language: String,
    pub auto_copy: bool,
    pub theme: Theme,
    pub vertical_toolbar: bool,
    pub text_percent: u16,
    /// Close the editor after a successful export (default on; errors keep it open).
    pub auto_close: bool,
    /// What the quick-save commands (`Ctrl+S`, the toolbar button) do.
    pub save_mode: SaveMode,
    pub show_bubbles: bool,
    pub system_notifications: bool,
    pub capture_cursor: bool,
    pub keep_selection: bool,
    pub last_saved_dir: String,
}

impl Default for General {
    fn default() -> Self {
        Self {
            language: String::new(),
            auto_copy: false,
            theme: Theme::System,
            vertical_toolbar: true,
            text_percent: 100,
            auto_close: true,
            save_mode: SaveMode::Folder,
            show_bubbles: true,
            system_notifications: true,
            capture_cursor: false,
            keep_selection: false,
            last_saved_dir: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    System,
    Light,
    Dark,
}

/// Where the quick-save path puts the file: silently into the screenshot folder
/// (the pre-4d behaviour) or through the "Save as…" dialog on every save.
///
/// Serialized like [`Theme`] — `save_mode = "folder"` / `"ask"` — so an old
/// profile without the key keeps the folder behaviour through
/// `#[serde(default)]` on [`General`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SaveMode {
    Folder,
    Ask,
}

#[derive(Debug, Clone, Serialize, Deserialize, Eq, PartialEq)]
#[serde(default)]
pub struct Hotkeys {
    /// e.g. "Print", "Ctrl+Print", "Alt+Print"; empty string = disabled
    pub main: String,
    pub save_fullscreen: String,
    pub copy_fullscreen: String,
    pub main_enabled: bool,
    pub save_fullscreen_enabled: bool,
    pub copy_fullscreen_enabled: bool,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            main: "Print".into(),
            save_fullscreen: "Ctrl+Print".into(),
            copy_fullscreen: "Alt+Print".into(),
            main_enabled: true,
            save_fullscreen_enabled: true,
            copy_fullscreen_enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Formats {
    /// "png" | "jpeg" | "bmp"
    pub format: String,
    pub jpeg_quality: u8,
}

impl Default for Formats {
    fn default() -> Self {
        Self {
            format: "png".into(),
            jpeg_quality: 90,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Optimize {
    Never,
    Always,
    OnSave,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub hotkeys: Hotkeys,
    pub formats: Formats,
    pub optimize: Optimize,
    pub autostart: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            general: General::default(),
            hotkeys: Hotkeys::default(),
            formats: Formats::default(),
            optimize: Optimize::Never,
            autostart: false,
        }
    }
}

impl Config {
    fn profile_dirs() -> (PathBuf, PathBuf) {
        let (base, old) =
            if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME").filter(|s| !s.is_empty()) {
                (PathBuf::from(dir), "lightshot-rs")
            } else if let Some(dir) = std::env::var_os("APPDATA").filter(|s| !s.is_empty()) {
                (PathBuf::from(dir), "LightshotRS")
            } else if let Some(dir) = std::env::var_os("HOME").filter(|s| !s.is_empty()) {
                (PathBuf::from(dir).join(".config"), "lightshot-rs")
            } else {
                (PathBuf::from("."), ".")
            };
        (base.join(env!("CARGO_PKG_NAME")), base.join(old))
    }
    pub fn config_dir() -> PathBuf {
        Self::profile_dirs().0
    }
    pub fn path() -> PathBuf {
        Self::config_dir().join("config.toml")
    }

    // Fall back to the previous profile until the first save, without mutating it.
    fn pick_profile(current: &Path, legacy: &Path) -> io::Result<PathBuf> {
        if !current.join("config.toml").try_exists()? && legacy.join("config.toml").is_file() {
            return Ok(legacy.to_owned());
        }
        Ok(current.to_owned())
    }
    pub fn read_dir_path() -> io::Result<PathBuf> {
        let (current, legacy) = Self::profile_dirs();
        Self::pick_profile(&current, &legacy)
    }

    pub fn read_from(p: &Path) -> io::Result<Self> {
        let text = match fs::read_to_string(p) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let mut cfg: Self = toml::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.message()))?;
        cfg.formats.jpeg_quality = cfg.formats.jpeg_quality.clamp(1, 100);
        cfg.general.text_percent = cfg.general.text_percent.clamp(90, 150);
        cfg.formats.format = match cfg.formats.format.to_ascii_lowercase().as_str() {
            "jpeg" | "jpg" => "jpeg",
            "bmp" => "bmp",
            _ => "png",
        }
        .into();
        Ok(cfg)
    }
    pub fn load() -> io::Result<Self> {
        Self::read_from(&Self::read_dir_path()?.join("config.toml"))
    }
    pub fn save_to(&self, p: &Path) -> io::Result<()> {
        let txt = toml::to_string_pretty(self).map_err(io::Error::other)?;
        atomic_write(p, txt.as_bytes())
    }
    /// Serialize the read/modify/replace sequence, not just the final rename.
    pub fn update(change: impl FnOnce(&mut Self) -> io::Result<()>) -> io::Result<()> {
        let path = Self::path();
        Self::update_at(&path, Self::load, change)
    }
    fn update_at(
        path: &Path,
        load: impl FnOnce() -> io::Result<Self>,
        change: impl FnOnce(&mut Self) -> io::Result<()>,
    ) -> io::Result<()> {
        let dir = path
            .parent()
            .ok_or_else(|| io::Error::other("Missing profile folder"))?;
        fs::create_dir_all(dir)?;
        let guard = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("settings.lock"))?;
        let start = std::time::Instant::now();
        loop {
            match guard.try_lock() {
                Ok(()) => break,
                Err(std::fs::TryLockError::WouldBlock)
                    if start.elapsed() < std::time::Duration::from_millis(800) =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(10))
                }
                Err(e) => return Err(e.into()),
            }
        }
        let mut current = load()?;
        change(&mut current)?;
        current.save_to(path)
    }
    pub fn merge_options(&mut self, old: &Self, new: &Self) {
        macro_rules! fields {
            ($($($name:ident).+),+) => {
                $(if old.$($name).+ != new.$($name).+ {
                    self.$($name).+.clone_from(&new.$($name).+);
                })+
            };
        }
        // The toolbar orientation belongs to the editor, never to the options dialog.
        fields!(
            general.language,
            general.auto_copy,
            general.theme,
            general.text_percent,
            general.auto_close,
            general.save_mode,
            general.show_bubbles,
            general.system_notifications,
            general.capture_cursor,
            general.keep_selection,
            general.last_saved_dir,
            formats.format,
            formats.jpeg_quality,
            optimize,
            autostart,
            hotkeys.main,
            hotkeys.save_fullscreen,
            hotkeys.copy_fullscreen,
            hotkeys.main_enabled,
            hotkeys.save_fullscreen_enabled,
            hotkeys.copy_fullscreen_enabled
        );
    }
    pub fn effective_language(&self) -> String {
        if !self.general.language.is_empty() {
            return self.general.language.clone();
        }
        crate::i18n::system_locale_code()
    }
}
#[test]
fn old_profile_is_read_only_until_first_save() {
    let tmp = std::env::temp_dir().join(format!("prtsc-profile-test-{}", std::process::id()));
    let (a, b) = (tmp.join("prtsc"), tmp.join("lightshot-rs"));
    fs::create_dir(&tmp).unwrap();
    assert_eq!(Config::pick_profile(&a, &b).unwrap(), a);
    let old = b"[hotkeys]\nmain = 'F9'\n[general]\nlanguage = 'ru'\n";
    atomic_write(&b.join("config.toml"), old).unwrap();
    let load =
        || Config::read_from(&Config::pick_profile(&a, &b).unwrap().join("config.toml")).unwrap();
    let mut cfg = load();
    assert_eq!(cfg.hotkeys.main, "F9");
    assert_eq!(cfg.general.language, "ru");
    assert!(!a.exists());
    cfg.hotkeys.main = "F10".into();
    cfg.save_to(&a.join("config.toml")).unwrap();
    assert_eq!(load().hotkeys.main, "F10");
    assert_eq!(fs::read(b.join("config.toml")).unwrap(), old);
    fs::remove_dir_all(tmp).unwrap();
}
/// Same-directory replacement: readers can only observe complete files.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("missing directory"))?;
    fs::create_dir_all(dir)?;
    let mut op = fs::OpenOptions::new();
    op.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        op.mode(0o600);
    }
    for i in 0..64 {
        let tmp = dir.join(format!(".prtsc-{}-{i}.tmp", std::process::id()));
        let mut f = match op.open(&tmp) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        let result = (|| {
            f.write_all(bytes)?;
            f.sync_all()?;
            drop(f);
            fs::rename(&tmp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        return result;
    }
    Err(io::Error::other("temporary files busy"))
}
#[test]
fn concurrent_profile_updates_preserve_other_fields() {
    let dir = std::env::temp_dir().join(format!("prtsc-update-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("config.toml");
    let initial = Config::default();
    initial.save_to(&path).unwrap();
    let mut options = initial.clone();
    options.general.text_percent = 125;
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            barrier.wait();
            Config::update_at(
                &path,
                || Config::read_from(&path),
                |c| {
                    c.general.vertical_toolbar = false;
                    Ok(())
                },
            )
            .unwrap();
        });
        barrier.wait();
        Config::update_at(
            &path,
            || Config::read_from(&path),
            |c| {
                c.merge_options(&initial, &options);
                Ok(())
            },
        )
        .unwrap();
    });
    let c = Config::read_from(&path).unwrap();
    assert!(!c.general.vertical_toolbar);
    assert_eq!(c.general.text_percent, 125);
    fs::write(&path, "[broken").unwrap();
    assert!(Config::update_at(&path, || Config::read_from(&path), |_| Ok(())).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "[broken");
    fs::remove_dir_all(dir).unwrap();
}
