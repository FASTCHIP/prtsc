//! Slice 4d — independent counterexamples for the new functionality.
//!
//! Written from SPEC 4d, not from any implementation: each test states the
//! requirement in the form that fails on the base tree (checkpoint `edit04c`)
//! because the field it names does not exist yet. A green run before the change
//! would mean the test does not test anything, so these are EXPECT-FAIL on the
//! base and EXPECT-PASS after the minimal implementation.

use super::*;
use crate::capture::{Capture, CapturedMonitor, Monitor};
use crate::config::{General, SaveMode};
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// Harness (same seams as the invariant suite)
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

fn cfg_saving_into(dir: &std::path::Path) -> Config {
    let mut cfg = Config::default();
    cfg.general.last_saved_dir = dir.display().to_string();
    cfg.general.system_notifications = false;
    cfg
}

fn fresh_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("prtsc-d4-new-{tag}-{}", std::process::id()));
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
// D1 — spec 4d-1: auto_close defaults to true, save_mode to folder
// ---------------------------------------------------------------------------

#[test]
fn d1_defaults_are_auto_close_true_and_save_mode_folder() {
    let g = General::default();
    assert!(
        g.auto_close,
        "SPEC 4d-1: General.auto_close must default to true"
    );
    assert_eq!(
        g.save_mode,
        SaveMode::Folder,
        "SPEC 4d-2: quick save into the screenshot folder is the default mode"
    );
    let cfg = Config::default();
    assert!(
        cfg.general.auto_close,
        "SPEC 4d-1: a fresh Config closes the editor after a successful export"
    );
    assert_eq!(cfg.general.save_mode, SaveMode::Folder);
}

// ---------------------------------------------------------------------------
// D2 — spec 4d-2: a profile written before the change reads as the defaults
// ---------------------------------------------------------------------------

#[test]
fn d2_old_profile_without_new_keys_gets_the_defaults() {
    let dir = fresh_dir("oldprofile");
    let p = dir.join("config.toml");
    // Exactly what the previous release wrote: no `auto_close`, no `save_mode`.
    let old = "[hotkeys]\nmain = 'F9'\n\n[general]\nlanguage = 'ru'\nauto_copy = true\nshow_bubbles = false\nlast_saved_dir = '/tmp/shots'\n";
    std::fs::write(&p, old).unwrap();
    let cfg = Config::read_from(&p).unwrap();
    assert!(
        cfg.general.auto_close,
        "SPEC 4d-1: an old profile without `auto_close` reads as true"
    );
    assert_eq!(
        cfg.general.save_mode,
        SaveMode::Folder,
        "SPEC 4d-2: an old profile without `save_mode` reads as folder"
    );
    // The rest of the profile is not collateral damage.
    assert_eq!(cfg.general.language, "ru");
    assert!(cfg.general.auto_copy);
    assert!(!cfg.general.show_bubbles);
    assert_eq!(cfg.general.last_saved_dir, "/tmp/shots");
    assert_eq!(cfg.hotkeys.main, "F9");

    // An empty file is the same story: `#[serde(default)]` from the top down.
    let empty = toml::from_str::<Config>("").unwrap();
    assert!(empty.general.auto_close);
    assert_eq!(empty.general.save_mode, SaveMode::Folder);
    std::fs::remove_dir_all(&dir).unwrap();
}

// ---------------------------------------------------------------------------
// D3 — spec 4d-2: `ask` survives write/read and is a real TOML key
// ---------------------------------------------------------------------------

#[test]
fn d3_save_mode_ask_round_trips_through_the_profile() {
    let dir = fresh_dir("roundtrip");
    let p = dir.join("config.toml");
    let mut cfg = Config::default();
    cfg.general.save_mode = SaveMode::Ask;
    cfg.save_to(&p).unwrap();
    let text = std::fs::read_to_string(&p).unwrap();
    assert!(
        text.contains("save_mode"),
        "SPEC 4d-2: the mode is a persisted field, text was:\n{text}"
    );
    let back = Config::read_from(&p).unwrap();
    assert_eq!(
        back.general.save_mode,
        SaveMode::Ask,
        "SPEC 4d-2: `ask` must read back as `ask`"
    );
    // ... and folder still round-trips, so the two values are distinct.
    let mut cfg = Config::default();
    cfg.general.save_mode = SaveMode::Folder;
    cfg.save_to(&p).unwrap();
    assert_eq!(
        Config::read_from(&p).unwrap().general.save_mode,
        SaveMode::Folder
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

// ---------------------------------------------------------------------------
// D4 — spec 4d-2: Cmd::Save in `ask` opens the dialog and writes nothing
// ---------------------------------------------------------------------------

#[test]
fn d4_save_in_ask_mode_opens_the_dialog_and_writes_nothing() {
    let dir = fresh_dir("ask");
    let mut cfg = cfg_saving_into(&dir);
    cfg.general.save_mode = SaveMode::Ask;
    let (ctx, mut app) = stage(cfg);
    let out = frame_cmd(&mut app, &ctx, Cmd::Save);
    assert!(
        app.save_dialog.is_some(),
        "SPEC 4d-2: \"Save\" in ask mode must open the save dialog"
    );
    assert_eq!(
        file_count(&dir),
        0,
        "SPEC 4d-2: \"Save\" in ask mode must not write into the folder"
    );
    assert_eq!(
        closes(&out),
        0,
        "SPEC 4d-2: nothing was exported, so nothing may close the window"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

// ---------------------------------------------------------------------------
// D5 — spec 4d-2: the ask dialog is a save dialog, not a silent retry
// ---------------------------------------------------------------------------

#[test]
fn d5_ask_mode_dialog_survives_a_frame_without_writing() {
    let dir = fresh_dir("askframe");
    let mut cfg = cfg_saving_into(&dir);
    cfg.general.save_mode = SaveMode::Ask;
    let (ctx, mut app) = stage(cfg);
    let _ = frame_cmd(&mut app, &ctx, Cmd::Save);
    assert!(app.save_dialog.is_some(), "draw: the dialog is up");
    // A second frame must neither drop the dialog nor export behind it.
    let _ = frame_cmd(&mut app, &ctx, Cmd::Save);
    assert!(
        app.save_dialog.is_some(),
        "SPEC 4d-2: the open dialog stays open"
    );
    assert_eq!(
        file_count(&dir),
        0,
        "SPEC 4d-2: an open dialog never writes on its own"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
