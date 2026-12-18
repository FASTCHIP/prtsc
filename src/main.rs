//! Local screenshots. No web transport.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod ui;

mod about;
mod actions;
mod app;
mod capture;
mod config;
mod desktop;
mod editor;
mod i18n;
mod options;
mod save_as;
mod single_instance;
mod tray;

use clap::{Parser, Subcommand};
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = env!("CARGO_PKG_NAME"),
    args_conflicts_with_subcommands = true,
    version,
    about = "Offline screenshot and annotation tool"
)]
struct Cli {
    /// Take a screenshot with selection overlay
    #[arg(long, conflicts_with_all = ["fullscreen", "copy_fullscreen"])]
    shot: bool,
    /// Capture whole screen instantly to file
    #[arg(long, conflicts_with_all = ["shot", "copy_fullscreen"])]
    fullscreen: bool,
    /// Capture whole screen instantly to clipboard
    #[arg(long, conflicts_with_all = ["shot", "fullscreen"])]
    copy_fullscreen: bool,
    /// Testing: preselect region in physical pixels "x,y,w,h"
    #[arg(long,allow_hyphen_values=true,conflicts_with_all=["fullscreen","copy_fullscreen"])]
    demo_select: Option<String>,
    /// Testing: jump straight to editing phase (with --demo-select)
    #[arg(long, requires = "demo_select")]
    edit: bool,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Render all editor primitives to a PNG for visual verification
    Selftest {
        #[arg(long, default_value = "selftest.png")]
        out: String,
    },
    /// Print a translated string for testing (e.g. `print-locale ru screenshot_plugin.save`)
    PrintLocale { locale: String, key: String },
    /// List embedded locale codes
    Locales,
    /// Show effective config (path + TOML)
    DumpConfig,
    #[cfg(target_os = "linux")]
    #[command(hide = true)]
    ClipboardOwner,
    /// Display local application information
    About,
    /// Open the configured screenshot directory
    OpenFolder,
    /// Options window
    Options,
    /// Run the tray app (default when no args); holds the single-instance lock
    Tray {
        /// Exit after N seconds (testing)
        #[arg(long, default_value_t = 0)]
        hold: u64,
    },
}

fn main() -> ExitCode {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::HiDpi::*;
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let cli = Cli::parse();
    #[cfg(target_os = "linux")]
    if matches!(cli.cmd, Some(Cmd::ClipboardOwner)) {
        return finish(actions::own_clipboard().map_err(|e| e.to_string()));
    }
    let cfg = match config::Config::load() {
        Ok(c) => c,
        Err(e) => {
            let path = config::Config::read_dir_path()
                .unwrap_or_else(|_| config::Config::config_dir())
                .join("config.toml");
            eprintln!("{}: {e}", path.display());
            return ExitCode::FAILURE;
        }
    };
    let locale = i18n::Locale::load(&cfg.effective_language())
        .or_else(|| i18n::Locale::load("en"))
        .expect("embedded en");
    if cli.fullscreen || cli.copy_fullscreen {
        use desktop::Notice;
        let mut notice = if cli.copy_fullscreen {
            Notice::Copied
        } else {
            Notice::saved(cfg.general.auto_copy)
        };
        let cap = match capture::capture(cfg.general.capture_cursor) {
            Ok(c) => c,
            Err(e) => {
                desktop::notify(&cfg, &locale, Notice::Failed);
                return finish(Err(e));
            }
        };
        let (virt, rgba) = cap.composite();
        let res = if cli.copy_fullscreen {
            actions::copy_to_clipboard(&rgba, virt.width, virt.height)
                .map(|_| eprintln!("copied to clipboard {}x{}", virt.width, virt.height))
        } else {
            actions::save_crop(&rgba, virt.width, virt.height, &cfg)
                .map_err(|e| e.to_string())
                .and_then(|p| {
                    eprintln!("saved: {}", p.display());
                    if cfg.general.auto_copy {
                        if let Err(e) = actions::copy_to_clipboard(&rgba, virt.width, virt.height) {
                            notice = Notice::CopyFailed;
                            return Err(e);
                        }
                    }
                    Ok(())
                })
        };
        if res.is_err() && notice != Notice::CopyFailed {
            notice = Notice::Failed;
        }
        desktop::notify(&cfg, &locale, notice);
        return match res {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        };
    }

    if cli.shot || cli.demo_select.is_some() {
        return run_overlay(&cli, cfg, locale);
    }
    match cli.cmd {
        Some(Cmd::Selftest { out }) => {
            let w = 400u32;
            let h = 200u32;
            let mut base = vec![40u8; (w * h * 4) as usize];
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    let o = (y as usize * w as usize + x as usize) * 4;
                    base[o] = (x * 255 / w as i32) as u8;
                    base[o + 1] = (y * 255 / h as i32) as u8;
                    base[o + 2] = 120;
                    base[o + 3] = 255;
                }
            }
            let anns = vec![
                editor::Ann::Line {
                    a: (10, 10),
                    b: (120, 40),
                    color: [255, 255, 255, 255],
                    width: 3,
                },
                editor::Ann::Arrow {
                    a: (10, 60),
                    b: (120, 90),
                    color: [255, 64, 64, 255],
                    width: 3,
                },
                editor::Ann::Rect {
                    a: (140, 10),
                    b: (240, 60),
                    color: [64, 200, 90, 255],
                    width: 3,
                },
                editor::Ann::Circle {
                    a: (260, 10),
                    b: (340, 60),
                    color: [255, 230, 0, 255],
                    width: 3,
                },
                editor::Ann::Pen {
                    pts: vec![(10, 120), (40, 150), (70, 120), (100, 150)],
                    color: [170, 90, 220, 255],
                    width: 3,
                },
                editor::Ann::Marker {
                    pts: vec![(120, 130), (160, 160)],
                    color: [255, 160, 32, 160],
                    width: 10,
                },
                editor::Ann::Text {
                    pos: (180, 110),
                    text: "Text Test 123".to_string(),
                    color: [255, 255, 255, 255],
                    size: 22,
                },
            ];
            let mut buf = editor::rasterize(&base, w, h, &anns);
            editor::blur_rect(&mut buf, w as usize, h as usize, (300, 120, 90, 70), 6);
            let path = std::path::Path::new(&out);
            match image::RgbaImage::from_raw(w, h, buf) {
                Some(img) => match img.save(path) {
                    Ok(()) => {
                        println!("selftest written: {}", path.display());
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("save error: {e}");
                        ExitCode::FAILURE
                    }
                },
                None => ExitCode::FAILURE,
            }
        }
        Some(Cmd::PrintLocale { locale, key }) => match i18n::Locale::load(&locale) {
            Some(l) => {
                println!("{}", l.t(&key));
                ExitCode::SUCCESS
            }
            None => {
                eprintln!("unknown locale: {locale}");
                ExitCode::FAILURE
            }
        },
        Some(Cmd::Locales) => {
            println!("{}", i18n::Locale::available().join(" "));
            ExitCode::SUCCESS
        }
        Some(Cmd::DumpConfig) => {
            let path = config::Config::path();
            println!("# {}", path.display());
            println!("{}", toml::to_string_pretty(&cfg).unwrap());
            ExitCode::SUCCESS
        }
        Some(Cmd::OpenFolder) => {
            let result = desktop::open_folder(&actions::default_save_dir(&cfg));
            if result.is_err() {
                desktop::notify(&cfg, &locale, desktop::Notice::FolderFailed);
            }
            finish(result.map_err(|e| e.to_string()))
        }
        Some(Cmd::About) => finish(about::run(cfg, locale)),
        Some(Cmd::Options) => finish(options::run(cfg, locale)),
        Some(Cmd::Tray { hold }) => finish(tray_mode(hold, cfg, locale)),
        None => finish(tray_mode(0, cfg, locale)),
        #[cfg(target_os = "linux")]
        Some(Cmd::ClipboardOwner) => unreachable!(),
    }
}
fn finish(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("prtsc: {e}");
            ExitCode::FAILURE
        }
    }
}
fn parse_demo(s: &str) -> Option<capture::Monitor> {
    let mut p = s.split(',').map(str::trim);
    let m = capture::Monitor {
        left: p.next()?.parse().ok()?,
        top: p.next()?.parse().ok()?,
        width: p.next()?.parse().ok()?,
        height: p.next()?.parse().ok()?,
    };
    (p.next().is_none() && m.bytes().is_some()).then_some(m)
}
fn run_overlay(cli: &Cli, cfg: config::Config, locale: i18n::Locale) -> ExitCode {
    let cap = match capture::capture(cfg.general.capture_cursor) {
        Ok(c) => c,
        Err(e) => return finish(Err(e)),
    };
    let demo = match cli.demo_select.as_deref() {
        Some(s) => match parse_demo(s).filter(|m| m.fits(cap.virt)) {
            Some(m) => Some(m),
            None => return finish(Err("Invalid selection".into())),
        },
        None => app::previous(&cfg),
    };
    let v = cap.virt;
    #[cfg(target_os = "linux")]
    let displays = capture::displays(v);
    let k = cap.scale.max(0.5);
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_decorations(false)
            .with_always_on_top()
            .with_resizable(false)
            .with_icon(ui::icon())
            .with_inner_size([v.width as f32 / k, v.height as f32 / k])
            .with_position([v.left as f32 / k, v.top as f32 / k]),
        ..Default::default()
    };
    finish(
        eframe::run_native(
            "prtsc — Capture",
            opts,
            Box::new(move |cc| {
                let editor = app::App::new(&cc.egui_ctx, cap, cfg, locale, demo);
                #[cfg(target_os = "linux")]
                let editor = editor.with_displays(displays);
                Ok(Box::new(editor))
            }),
        )
        .map_err(|e| e.to_string()),
    )
}
fn tray_mode(hold: u64, cfg: config::Config, locale: i18n::Locale) -> Result<(), String> {
    let Some(_guard) =
        single_instance::acquire(&config::Config::config_dir()).map_err(|e| e.to_string())?
    else {
        eprintln!("Already running");
        return Ok(());
    };
    if hold > 0 {
        std::thread::sleep(std::time::Duration::from_secs(hold));
        return Ok(());
    }
    tray::run(cfg, locale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::{Capture, CapturedMonitor, Monitor};
    #[test]
    fn selection_limits() {
        for s in [
            "1,2,-1,4",
            "0,0,0,1",
            "1,x,3,4",
            "1,2,3,4,5",
            "0,0,4294967295,4294967295",
        ] {
            assert!(parse_demo(s).is_none());
        }
        assert_eq!(parse_demo("-10,2,5,7").unwrap().left, -10);
    }
    #[test]
    fn crop_negative_origin_and_gap() {
        let v = Monitor {
            left: -2,
            top: -1,
            width: 5,
            height: 1,
        };
        let c = Capture {
            virt: v,
            scale: 1.,
            monitors: vec![
                CapturedMonitor {
                    monitor: Monitor { width: 2, ..v },
                    rgba: [1, 2, 3, 255].repeat(2),
                },
                CapturedMonitor {
                    monitor: Monitor {
                        left: 1,
                        width: 2,
                        ..v
                    },
                    rgba: [6, 7, 8, 255].repeat(2),
                },
            ],
        };
        assert_eq!(
            c.crop(Monitor {
                left: -1,
                width: 3,
                ..v
            }),
            [1, 2, 3, 255, 0, 0, 0, 255, 6, 7, 8, 255]
        );
        assert!(c.crop(Monitor { left: 3, ..v }).is_empty());
    }
    #[test]
    fn legacy_config_and_atomic_replace() {
        let p = std::env::temp_dir()
            .join(format!("prtsc-cfg-{}", std::process::id()))
            .join("config.toml");
        config::atomic_write(
            &p,
            b"[general]\nlanguage='ru'\n[proxy]\nmode='system'\n[formats]\njpeg_quality=201",
        )
        .unwrap();
        let cfg = config::Config::read_from(&p).unwrap();
        assert_eq!(cfg.formats.jpeg_quality, 100);
        assert_eq!(cfg.general.language, "ru");
        cfg.save_to(&p).unwrap();
        assert!(!std::fs::read_to_string(&p).unwrap().contains("proxy"));
        config::atomic_write(&p, b"[invalid").unwrap();
        assert!(config::Config::read_from(&p).is_err());
        std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }
    #[test]
    fn shortcut_aliases() {
        for token in ["Print", "PrtSc", "PRTSCR", "PrintScreen"] {
            assert_eq!(tray::parse_hotkey(token), Some((0, 44)));
        }
        assert_eq!(tray::parse_hotkey("ctrl + Shift + f10"), Some((6, 121)));
    }
    #[test]
    fn reject_bad_and_duplicate_shortcuts() {
        for token in [
            "F25",
            "F0",
            "F12",
            "Esc",
            "P",
            "Ctrl+",
            "Ctrl+Alt",
            "Ctrl+Ctrl+Print",
            "F2+F4",
            "Unknown",
            "+F2",
        ] {
            assert!(tray::parse_hotkey(token).is_none(), "{token}");
        }
        let mut h = config::Hotkeys {
            main: "CTRL+PrtSc".into(),
            ..Default::default()
        };
        assert_eq!(tray::validate(&h), Err(true));
        h.main_enabled = false;
        assert!(tray::validate(&h).is_ok());
    }
    #[test]
    fn locale_fallback_and_offline_assets() {
        assert_eq!(i18n::Locale::available().len(), 51);
        assert_eq!(
            i18n::Locale::load("ru_RU.UTF-8")
                .unwrap()
                .t("screenshot_app.options"),
            "Настройки"
        );
        for text in i18n::LABELS.lines().skip(1) {
            let code = text.split_once('|').unwrap().0;
            let loc = i18n::Locale::load(code).unwrap();
            for term in [
                "prntscr.", "https://", "http://", "proxy", "upload", "gallery", "share_",
                "sign_in",
            ] {
                assert!(!text.to_lowercase().contains(term), "{code}: {term}");
            }
            for (_, key, _) in ui::BUTTONS {
                if !key.is_empty() {
                    let name = format!("screenshot_plugin.{key}");
                    assert_ne!(loc.t(&name), name);
                }
            }
        }
    }
    #[test]
    fn marker_does_not_accumulate() {
        use editor::Ann;
        let b = [0, 0, 0, 255].repeat(100);
        let a = Ann::Marker {
            pts: vec![(0, 1), (8, 1), (0, 1)],
            width: 3,
            color: [255; 4],
        };
        assert_eq!(
            &editor::rasterize(&b, 10, 10, &[a])[48..52],
            &[110, 110, 110, 255]
        );
    }
    #[test]
    fn blur_order_and_clipping() {
        use editor::Ann;
        let mut b = [0, 0, 0, 255].repeat(100);
        b[0] = 255;
        let a = Ann::Blur {
            level: 1,
            a: (-4, -4),
            b: (10, 10),
        };
        let line = Ann::Pen {
            pts: vec![(5, 5)],
            width: 1,
            color: [255; 4],
        };
        let p = editor::rasterize(&b, 10, 10, &[a.clone(), line.clone()]);
        assert_eq!(p[220], 255);
        assert_ne!(p, editor::rasterize(&b, 10, 10, &[line, a]));
        editor::blur_rect(&mut b, 10, 10, (u32::MAX, 2, 20, 20), 15);
        assert_eq!(b[0], 255);
    }
}
