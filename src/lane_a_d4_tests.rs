//! Slice 4d: `General::auto_close` defaults to on and `General::save_mode`
//! chooses between the silent folder save and the "Save as…" dialog.
//!
//! The suite pins the four seams the spec names: the config defaults and their
//! TOML round-trip, the branch `Cmd::Save` takes in each mode, and the fact
//! that a successful export — and only a successful one — closes the window.
use super::*;
use crate::capture::{Capture, CapturedMonitor, Monitor};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

/// 240x180 white screen with the whole monitor selected: `area()` is `Some`,
/// so every export below is a real export.
fn stage(cfg: Config) -> (Context, App) {
    let ctx = Context::default();
    let v = Monitor {
        left: 0,
        top: 0,
        width: 240,
        height: 180,
    };
    let cap = Capture {
        virt: v,
        scale: 1.,
        monitors: vec![CapturedMonitor {
            monitor: v,
            rgba: vec![255; (v.width * v.height * 4) as usize],
        }],
    };
    let app = App::new(&ctx, cap, cfg, Locale::load("ru").unwrap(), Some(v));
    (ctx, app)
}

/// A config that writes into `dir`, keeps the window open and stays silent on
/// the desktop: the quiet baseline every export test starts from.
fn config_for(dir: &Path) -> Config {
    let mut cfg = Config::default();
    cfg.general.last_saved_dir = dir.display().to_string();
    cfg.general.auto_close = false;
    cfg.general.system_notifications = false;
    cfg.general.auto_copy = false;
    cfg
}

/// Unique scratch folder per test: the tests run in parallel and every one of
/// them writes real PNG files.
fn scratch(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("prtsc-d4-{tag}-{}-{nanos}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn files_in(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// How many `ViewportCommand::Close` the context hands to the backend. Commands
/// queue in the viewport until the end of a pass, so one empty frame collects
/// what `App::apply`/`export` sent outside of one.
fn close_requests(ctx: &Context) -> usize {
    let out = ctx.run(egui::RawInput::default(), |_| {});
    out.viewport_output
        .values()
        .flat_map(|vp| vp.commands.iter())
        .filter(|c| matches!(c, ViewportCommand::Close))
        .count()
}

// ---------------------------------------------------------------------------
// Defaults and profile compatibility
// ---------------------------------------------------------------------------

/// The new defaults: close after a successful export, save straight into the
/// folder. `Config::default()` and `General::default()` must agree, because the
/// profile is assembled from the latter.
#[test]
fn d4_defaults_close_after_export_and_save_into_the_folder() {
    let g = crate::config::General::default();
    assert!(
        g.auto_close,
        "4d: the editor closes after a successful export"
    );
    assert_eq!(
        g.save_mode,
        SaveMode::Folder,
        "4d: the default save mode keeps the previous quick-save behaviour"
    );
    let cfg = Config::default();
    assert!(cfg.general.auto_close);
    assert_eq!(cfg.general.save_mode, SaveMode::Folder);
}

/// A profile written before 4d has neither key. `#[serde(default)]` on
/// `General` must fill both with the new defaults and keep the old values.
#[test]
fn d4_old_profile_without_new_keys_gets_the_new_defaults() {
    let dir = scratch("old-profile");
    let path = dir.join("config.toml");
    let old = b"[hotkeys]\nmain = 'F9'\n\
                [general]\nlanguage = 'ru'\nauto_copy = true\ntheme = 'dark'\n\
                text_percent = 110\nlast_saved_dir = '/tmp/shots'\n";
    crate::config::atomic_write(&path, old).unwrap();
    let cfg = Config::read_from(&path).unwrap();
    assert_eq!(cfg.hotkeys.main, "F9", "4d: the old keys still load");
    assert_eq!(cfg.general.language, "ru");
    assert!(cfg.general.auto_copy);
    assert_eq!(cfg.general.theme, crate::config::Theme::Dark);
    assert_eq!(cfg.general.text_percent, 110);
    assert_eq!(cfg.general.last_saved_dir, "/tmp/shots");
    assert!(cfg.general.auto_close, "4d: a missing auto_close means on");
    assert_eq!(
        cfg.general.save_mode,
        SaveMode::Folder,
        "4d: a missing save_mode means the folder"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A profile that explicitly turned the close off keeps it off: the new default
/// must not override a decision the user already made.
#[test]
fn d4_explicit_auto_close_false_survives_a_reload() {
    let dir = scratch("explicit-false");
    let path = dir.join("config.toml");
    let text = b"[general]\nauto_close = false\n";
    crate::config::atomic_write(&path, text).unwrap();
    let cfg = Config::read_from(&path).unwrap();
    assert!(!cfg.general.auto_close);
    assert_eq!(cfg.general.save_mode, SaveMode::Folder);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `SaveMode` serializes like `Theme`: a lowercase string, not a table and not
/// the Rust variant name.
#[test]
fn d4_save_mode_round_trips_ask_through_the_profile() {
    let dir = scratch("roundtrip");
    let path = dir.join("config.toml");
    let mut cfg = Config::default();
    cfg.general.save_mode = SaveMode::Ask;
    cfg.general.auto_close = false;
    cfg.save_to(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("save_mode = \"ask\""),
        "4d: save_mode must serialize as a lowercase string, got:\n{text}"
    );
    assert!(
        !text.contains("Ask"),
        "4d: no Rust variant names in the profile"
    );
    let back = Config::read_from(&path).unwrap();
    assert_eq!(back.general.save_mode, SaveMode::Ask);
    assert!(!back.general.auto_close);
    // And back again: the folder mode survives the same trip.
    let mut cfg = back;
    cfg.general.save_mode = SaveMode::Folder;
    cfg.save_to(&path).unwrap();
    assert_eq!(
        Config::read_from(&path).unwrap().general.save_mode,
        SaveMode::Folder
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// Which path `Cmd::Save` takes
// ---------------------------------------------------------------------------

/// In "ask" mode the quick save only opens the dialog: `save_dialog` is set,
/// nothing is written, and repeating `Ctrl+S` still writes nothing.
#[test]
fn d4_save_at_ask_opens_the_dialog_and_writes_nothing() {
    let dir = scratch("ask");
    let mut cfg = config_for(&dir);
    cfg.general.save_mode = SaveMode::Ask;
    let (ctx, mut app) = stage(cfg);
    assert_eq!(
        app.area().map(|m| m.width),
        Some(240),
        "precondition: a crop exists"
    );

    app.apply(Cmd::Save, &ctx);
    assert!(
        app.save_dialog.is_some(),
        "4d: Ctrl+S in ask mode has to open Save as…"
    );
    assert!(
        files_in(&dir).is_empty(),
        "4d: the dialog must not write before the user confirms, found {:?}",
        files_in(&dir)
    );
    // The toolbar button and Ctrl+S resolve to the same command, so a second
    // press while the dialog is pending must still keep the folder empty.
    app.apply(Cmd::Save, &ctx);
    assert!(app.save_dialog.is_some());
    assert!(files_in(&dir).is_empty());
    assert_eq!(
        close_requests(&ctx),
        0,
        "4d: nothing was exported, nothing closes"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// In "folder" mode the quick save is the old silent path: a file appears in
/// the configured folder and no dialog is opened.
#[test]
fn d4_save_at_folder_writes_the_file_without_a_dialog() {
    let dir = scratch("folder");
    let cfg = config_for(&dir);
    assert_eq!(cfg.general.save_mode, SaveMode::Folder);
    let (ctx, mut app) = stage(cfg);

    app.apply(Cmd::Save, &ctx);
    assert!(
        app.save_dialog.is_none(),
        "4d: folder mode never asks where to save"
    );
    let files = files_in(&dir);
    assert_eq!(
        files.len(),
        1,
        "4d: one quick save = one file, found {files:?}"
    );
    assert!(
        files[0].ends_with(".png"),
        "4d: the configured format is used"
    );
    assert!(dir.join(&files[0]).is_file());
    assert!(app.status.is_some(), "the confirmation bubble is unchanged");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `Ctrl+Shift+S` and the "Save as…" button keep their own path in both modes,
/// and `Ctrl+S` still maps to `Cmd::Save`: 4d changes the target of the command,
/// not the key map.
#[test]
fn d4_shortcuts_still_reach_save_and_save_as() {
    let dir = scratch("shortcuts");
    let mut cfg = config_for(&dir);
    cfg.general.save_mode = SaveMode::Ask;
    let (ctx, mut app) = stage(cfg);
    assert_eq!(app.key(Key::S, egui::Modifiers::CTRL), Some(Cmd::Save));
    assert_eq!(
        app.key(Key::S, egui::Modifiers::CTRL | egui::Modifiers::SHIFT),
        Some(Cmd::SaveAs)
    );
    app.apply(Cmd::SaveAs, &ctx);
    assert!(app.save_dialog.is_some(), "Save as… still opens the dialog");
    assert!(files_in(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// Closing the editor
// ---------------------------------------------------------------------------

/// The spec's whole point: a successful export closes the window when
/// `auto_close` is on.
#[test]
fn d4_successful_export_closes_the_window_when_auto_close_is_on() {
    let dir = scratch("close-on");
    let mut cfg = config_for(&dir);
    cfg.general.auto_close = true;
    let (ctx, mut app) = stage(cfg);

    app.apply(Cmd::Save, &ctx);
    assert_eq!(
        files_in(&dir).len(),
        1,
        "precondition: the export succeeded"
    );
    assert_eq!(
        close_requests(&ctx),
        1,
        "4d: auto_close = true closes the window once the file is written"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The invariant: `auto_close = false` keeps the editor open after the same
/// successful export.
#[test]
fn d4_auto_close_false_keeps_the_editor_open_after_export() {
    let dir = scratch("close-off");
    let mut cfg = config_for(&dir);
    cfg.general.auto_close = false;
    let (ctx, mut app) = stage(cfg);

    app.apply(Cmd::Save, &ctx);
    assert_eq!(
        files_in(&dir).len(),
        1,
        "precondition: the export succeeded"
    );
    assert_eq!(
        close_requests(&ctx),
        0,
        "4d: an explicit opt-out must never be closed by an export"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A failed export never closes the window, even with `auto_close` on: the user
/// has to see the error and retry. The folder is made unusable by pointing the
/// profile at a relative path, which the export rejects before any write.
#[test]
fn d4_failed_export_keeps_the_window_open_even_when_auto_close_is_on() {
    let mut cfg = Config::default();
    cfg.general.auto_close = true;
    cfg.general.system_notifications = false;
    cfg.general.last_saved_dir = "relative-folder-that-is-not-allowed".into();
    let (ctx, mut app) = stage(cfg);

    app.apply(Cmd::Save, &ctx);
    assert!(
        app.status.as_deref().is_some_and(|s| !s.is_empty()),
        "4d: the failure has to be reported in the editor"
    );
    assert_eq!(
        close_requests(&ctx),
        0,
        "4d: an error keeps the editor open so the user can retry"
    );
}

/// Ask mode never closes the window by itself either: until the dialog is
/// confirmed there is no export, and the dialog itself stays on screen.
#[test]
fn d4_ask_mode_does_not_close_before_the_dialog_is_confirmed() {
    let dir = scratch("ask-close");
    let mut cfg = config_for(&dir);
    cfg.general.save_mode = SaveMode::Ask;
    cfg.general.auto_close = true;
    let (ctx, mut app) = stage(cfg);

    app.apply(Cmd::Save, &ctx);
    assert!(app.save_dialog.is_some());
    assert_eq!(
        close_requests(&ctx),
        0,
        "4d: opening the dialog is not an export"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
