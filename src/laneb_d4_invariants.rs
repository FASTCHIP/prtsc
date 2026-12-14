//! Slice 4d — invariants that must keep passing.
//!
//! These tests describe behaviour the base tree already has and that SPEC 4d
//! explicitly leaves alone: "Save as…" always asks, Ctrl+S / Ctrl+Shift+S keep
//! their meaning, a quick save in the default (folder) mode writes a file and
//! opens no dialog, a failed export leaves the window open, and `auto_close`
//! stays a user setting that survives a config round-trip.
//!
//! Every test here compiles against the base tree, so a pass on the checkpoint
//! is a real pass, and any red after the 4d change is a regression.

use super::*;
use crate::capture::{Capture, CapturedMonitor, Monitor};
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

fn capture(v: Monitor) -> Capture {
    Capture {
        virt: v,
        scale: 1.,
        monitors: vec![CapturedMonitor {
            monitor: v,
            rgba: vec![255; (v.width * v.height * 4) as usize],
        }],
    }
}

/// 240x180 screen, one monitor, full-screen selection.
fn stage(cfg: Config) -> (Context, App) {
    let ctx = Context::default();
    let v = Monitor {
        left: 0,
        top: 0,
        width: 240,
        height: 180,
    };
    let app = App::new(&ctx, capture(v), cfg, Locale::load("ru").unwrap(), Some(v));
    (ctx, app)
}

/// A config whose quick save lands in `dir` and never touches the desktop
/// notification path (which is a Win32/tray call and has no place in a test).
fn cfg_saving_into(dir: &std::path::Path) -> Config {
    let mut cfg = Config::default();
    cfg.general.last_saved_dir = dir.display().to_string();
    cfg.general.system_notifications = false;
    cfg
}

fn fresh_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("prtsc-d4-inv-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn file_count(dir: &std::path::Path) -> usize {
    match std::fs::read_dir(dir) {
        Ok(rd) => rd.count(),
        Err(_) => 0,
    }
}

/// One real UI frame; the command is applied inside the frame the way a key or
/// a click applies it, so any viewport command it sends is collected by `run`.
fn frame_cmd(app: &mut App, ctx: &Context, cmd: Cmd) -> egui::FullOutput {
    ctx.run(egui::RawInput::default(), |c| {
        app.apply(cmd, c);
        app.frame(c, None);
    })
}

fn closes(out: &egui::FullOutput) -> usize {
    out.viewport_output
        .values()
        .flat_map(|v| v.commands.iter())
        .filter(|c| matches!(c, ViewportCommand::Close))
        .count()
}

// ---------------------------------------------------------------------------
// I1 — quick save in the default mode: file written, no dialog
// ---------------------------------------------------------------------------

#[test]
fn inv_quick_save_writes_a_file_and_opens_no_dialog() {
    let dir = fresh_dir("quick");
    let (ctx, mut app) = stage(cfg_saving_into(&dir));
    let out = frame_cmd(&mut app, &ctx, Cmd::Save);
    assert_eq!(
        file_count(&dir),
        1,
        "I1: the default save mode writes the crop into the screenshot folder"
    );
    assert!(
        app.save_dialog.is_none(),
        "I1: the default save mode must not open the save dialog"
    );
    assert!(
        app.status.is_some(),
        "I1: the success notice is reported in the editor"
    );
    drop(out);
    std::fs::remove_dir_all(&dir).unwrap();
}

// ---------------------------------------------------------------------------
// I2 — "Save as…" always asks and writes nothing by itself
// ---------------------------------------------------------------------------

#[test]
fn inv_save_as_always_opens_the_dialog_and_writes_nothing() {
    let dir = fresh_dir("saveas");
    let (ctx, mut app) = stage(cfg_saving_into(&dir));
    let _ = frame_cmd(&mut app, &ctx, Cmd::SaveAs);
    assert!(
        app.save_dialog.is_some(),
        "I2: \"Save as…\" opens the dialog"
    );
    assert_eq!(
        file_count(&dir),
        0,
        "I2: opening the dialog must not write the crop"
    );
    assert!(
        app.last_folder.is_none(),
        "I2: nothing was exported, so no folder was recorded"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

// ---------------------------------------------------------------------------
// I3 — explicit auto_close = false: export succeeds, the window stays
// ---------------------------------------------------------------------------

#[test]
fn inv_auto_close_false_keeps_the_window_open() {
    let dir = fresh_dir("noclose");
    let mut cfg = cfg_saving_into(&dir);
    cfg.general.auto_close = false;
    let (ctx, mut app) = stage(cfg);
    let out = frame_cmd(&mut app, &ctx, Cmd::Save);
    assert_eq!(file_count(&dir), 1, "I3: the file is still written");
    assert_eq!(
        closes(&out),
        0,
        "I3: auto_close = false must not close the window"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

// ---------------------------------------------------------------------------
// I4 — explicit auto_close = true: a successful export closes the window
// ---------------------------------------------------------------------------

#[test]
fn inv_auto_close_true_closes_after_a_successful_export() {
    let dir = fresh_dir("close");
    let mut cfg = cfg_saving_into(&dir);
    cfg.general.auto_close = true;
    let (ctx, mut app) = stage(cfg);
    let out = frame_cmd(&mut app, &ctx, Cmd::Save);
    assert_eq!(file_count(&dir), 1, "I4: the file was written");
    assert_eq!(
        closes(&out),
        1,
        "I4: auto_close = true closes the window exactly once"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

// ---------------------------------------------------------------------------
// I5 — a failed export keeps the window open even with auto_close = true
// ---------------------------------------------------------------------------

#[test]
fn inv_failed_export_keeps_the_window_open_and_reports_the_error() {
    // A regular file where a folder is expected: `acceptable_dir` rejects it,
    // so the export fails before anything is written.
    let bogus = std::env::temp_dir().join(format!("prtsc-d4-inv-file-{}", std::process::id()));
    std::fs::write(&bogus, b"not a folder").unwrap();
    let mut cfg = Config::default();
    cfg.general.last_saved_dir = bogus.display().to_string();
    cfg.general.system_notifications = false;
    cfg.general.auto_close = true;
    let (ctx, mut app) = stage(cfg);
    let out = frame_cmd(&mut app, &ctx, Cmd::Save);
    assert_eq!(
        closes(&out),
        0,
        "I5: a failed export must leave the window open"
    );
    let status = app.status.as_deref().unwrap_or_default();
    assert!(
        status.starts_with("Ошибка"),
        "I5: the failure is reported in the editor, got {status:?}"
    );
    let _ = std::fs::remove_file(&bogus);
}

// ---------------------------------------------------------------------------
// I6 — auto_close stays a persisted user setting
// ---------------------------------------------------------------------------

#[test]
fn inv_auto_close_false_survives_a_config_round_trip() {
    let dir = fresh_dir("cfg");
    let p = dir.join("config.toml");
    let mut cfg = Config::default();
    cfg.general.auto_close = false;
    cfg.save_to(&p).unwrap();
    let back = Config::read_from(&p).unwrap();
    assert!(
        !back.general.auto_close,
        "I6: turning the checkbox off must persist"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
