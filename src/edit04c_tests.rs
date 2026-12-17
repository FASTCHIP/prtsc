//! Regression suite for slice 4c: independent counterexamples for SPEC 4c
//! (S1..S12), kept as a test-only module next to the editor state machine.
//!
//! The suite was first written against the base tree (checkpoint `move04b`,
//! before any 4c implementation) so that every requirement has a test that
//! failed before the feature existed and passes after it. It encodes what
//! spec-4c.md requires through the existing seams (gesture / key event /
//! command / journal entry), so a broken requirement fails at the behaviour
//! rather than at the compiler.
use super::*;
use crate::capture::{Capture, CapturedMonitor, Monitor};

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

/// 240x180 white screen, one monitor, full-screen selection: the stage every
/// gesture below plays on.
fn stage() -> (Context, App) {
    let ctx = Context::default();
    let v = Monitor {
        left: 0,
        top: 0,
        width: 240,
        height: 180,
    };
    let app = App::new(
        &ctx,
        capture(v),
        Config::default(),
        Locale::load("ru").unwrap(),
        Some(v),
    );
    (ctx, app)
}

/// Stage with a hand-built annotation list and a journal that "added" them.
/// The 4c journal names annotations by id, so the hand-built stack carries the
/// matching id vector and ids the next allocation would hand out.
fn with_anns(anns: Vec<Ann>) -> (Context, App) {
    let (ctx, mut app) = stage();
    app.sel = Some(app.bounds());
    let ids: Vec<AnnId> = (0..anns.len() as AnnId).collect();
    app.steps = ids.iter().map(|&id| Step::Add { id }).collect();
    app.anns = anns;
    app.ids = ids;
    app.next_id = app.anns.len() as AnnId;
    app.refresh(&ctx);
    (ctx, app)
}

fn rect(y: i32) -> Ann {
    Ann::Rect {
        a: (20, y),
        b: (80, y + 40),
        color: [255, 64, 64, 255],
        width: 3,
    }
}

/// Pick the annotation under `p` with the Move tool, exactly as a click does.
fn pick_at(app: &mut App, ctx: &Context, p: Pos2) -> Option<usize> {
    app.tool = Tool::Move;
    app.press(p);
    app.release(p, ctx);
    app.pick
}

fn key_ev(key: Key, modifiers: egui::Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

/// One real UI frame with the given input events, driven through `App::frame`
/// so the key filters (typing, drag in flight, bar) are the ones the user meets.
fn frame_with(app: &mut App, ctx: &Context, events: Vec<Event>) {
    let raw = egui::RawInput {
        events,
        ..Default::default()
    };
    let _ = ctx.run(raw, |c| {
        app.frame(c, None);
    });
}

fn field_focused(ctx: &Context) -> bool {
    ctx.memory(|m| m.has_focus(egui::Id::new("annotation-text")))
}

fn stroke_gesture(app: &mut App, ctx: &Context, from: Pos2, to: Pos2) {
    app.press(from);
    app.release(to, ctx);
}

// ---------------------------------------------------------------------------
// S2 — a style command restyles the picked annotation and is ONE step
// ---------------------------------------------------------------------------

/// S2: with a pick, `Cmd::Stroke(level)` changes the picked annotation's
/// thickness, syncs the toolbar level and writes exactly one journal step.
#[test]
fn s2_stroke_command_changes_the_picked_annotation_and_is_one_step() {
    let (ctx, mut app) = with_anns(vec![rect(20)]);
    assert_eq!(
        pick_at(&mut app, &ctx, pos2(50., 20.)),
        Some(0),
        "the rectangle's top edge has to be pickable for this test to mean anything"
    );
    app.apply(Cmd::Stroke(2), &ctx);
    match &app.anns[0] {
        Ann::Rect { width, .. } => assert_eq!(
            *width,
            editor::stroke_width(2),
            "S2: the picked annotation must take the new thickness"
        ),
        other => panic!("expected a rectangle, got {other:?}"),
    }
    assert_eq!(
        app.stroke_level, 2,
        "S2: the toolbar level syncs to the pick"
    );
    assert_eq!(app.steps.len(), 2, "S2: one command = exactly one step");
    assert!(app.redo.is_empty(), "S2: a real edit clears redo");
}

/// S2: the same for `Cmd::TextSize(level)` on a picked text.
#[test]
fn s2_text_size_command_changes_the_picked_text() {
    let text = Ann::Text {
        pos: (30, 30),
        text: "hi".to_string(),
        color: [0, 0, 0, 255],
        size: 20,
    };
    let (ctx, mut app) = with_anns(vec![text]);
    assert_eq!(pick_at(&mut app, &ctx, pos2(35., 40.)), Some(0));
    app.apply(Cmd::TextSize(2), &ctx);
    match &app.anns[0] {
        Ann::Text { size, .. } => assert_eq!(
            *size,
            editor::text_size(2),
            "S2: text size follows the pick"
        ),
        other => panic!("expected text, got {other:?}"),
    }
    assert_eq!(app.text_level, 2, "S2: the toolbar level syncs to the pick");
    assert_eq!(app.steps.len(), 2, "S2: one command = exactly one step");
}

/// S2 + S4: a restyle forks the history like a 4b move did — one step, redo
/// dropped.
#[test]
fn s2_style_command_forks_the_history_like_4b() {
    let (ctx, mut app) = with_anns(vec![rect(20)]);
    // A second annotation, then undo it: steps = 1, redo = 1.
    app.tool = Tool::Line;
    stroke_gesture(&mut app, &ctx, pos2(10., 170.), pos2(120., 170.));
    app.apply(Cmd::Undo, &ctx);
    assert!(app.redo.len() == 1, "the fixture needs one redo entry");
    assert_eq!(pick_at(&mut app, &ctx, pos2(50., 20.)), Some(0));
    let steps = app.steps.len();
    app.apply(Cmd::Stroke(2), &ctx);
    assert_eq!(
        app.steps.len(),
        steps + 1,
        "S2: a restyle that changes something is one step"
    );
    assert!(app.redo.is_empty(), "S2: a real edit forks the history");
    match &app.anns[0] {
        Ann::Rect { width, .. } => assert_eq!(*width, editor::stroke_width(2)),
        other => panic!("expected a rectangle, got {other:?}"),
    }
}

/// S3 says explicitly: a picked annotation without style (Blur, Pixelate)
/// must not take a step, must not panic and must not even move the global
/// level. The spec calls this out as something a test has to pin down.
#[test]
fn s3_blur_and_pixelate_have_no_style_and_ignore_the_commands() {
    for ann in [
        Ann::Blur {
            level: 1,
            a: (20, 20),
            b: (100, 80),
        },
        Ann::Pixelate {
            level: 1,
            a: (20, 20),
            b: (100, 80),
        },
    ] {
        let (ctx, mut app) = with_anns(vec![ann.clone()]);
        app.stroke_level = 1;
        app.text_level = 1;
        assert_eq!(
            pick_at(&mut app, &ctx, pos2(60., 50.)),
            Some(0),
            "{ann:?} answers for its whole box, so it must be pickable here"
        );
        let before = app.anns.clone();
        app.apply(Cmd::Stroke(2), &ctx);
        app.apply(Cmd::TextSize(0), &ctx);
        app.apply(Cmd::Color, &ctx);
        assert_eq!(
            app.anns, before,
            "S3: a style-less annotation cannot change"
        );
        assert_eq!(app.steps.len(), 1, "S3: no step for a style-less pick");
        assert_eq!(
            app.stroke_level, 1,
            "S3: with a style-less pick the global level must not move either"
        );
        assert_eq!(app.text_level, 1, "S3: nor the text size level");
    }
}

/// S2: `Cmd::Color` carries no value at all — it only opens the palette — so
/// by itself it can never be a style edit and must write no step.
#[test]
fn s2_color_command_carries_no_value_and_writes_no_step() {
    let (ctx, mut app) = with_anns(vec![rect(20)]);
    assert_eq!(pick_at(&mut app, &ctx, pos2(50., 20.)), Some(0));
    let before = app.anns.clone();
    app.apply(Cmd::Color, &ctx);
    assert_eq!(app.steps.len(), 1, "opening the palette is not an edit");
    assert_eq!(
        app.anns, before,
        "no colour can change without a colour value"
    );
}

/// S2/S4: with no pick a style command is the 0.1.4 behaviour — it moves the
/// global level only, and never touches an existing annotation.
#[test]
fn s2_style_command_without_a_pick_only_moves_the_global_level() {
    let (ctx, mut app) = with_anns(vec![rect(20)]);
    app.pick = None;
    let before = app.anns.clone();
    app.apply(Cmd::Stroke(2), &ctx);
    app.apply(Cmd::TextSize(0), &ctx);
    assert_eq!((app.stroke_level, app.text_level), (2, 0));
    assert_eq!(app.anns, before, "no pick, no restyle");
    assert_eq!(app.steps.len(), 1, "no pick, no step");
}

// ---------------------------------------------------------------------------
// S4 — a command with the same value writes nothing
// ---------------------------------------------------------------------------

/// S4: the value is already on the annotation, so nothing may enter the
/// journal and the redo stack has to survive.
#[test]
fn s4_a_command_that_changes_nothing_writes_no_step_and_keeps_redo() {
    let same = Ann::Rect {
        a: (20, 20),
        b: (80, 60),
        color: [255, 64, 64, 255],
        width: editor::stroke_width(2),
    };
    let (ctx, mut app) = with_anns(vec![same]);
    app.stroke_level = 2;
    app.tool = Tool::Line;
    stroke_gesture(&mut app, &ctx, pos2(10., 170.), pos2(120., 170.));
    app.apply(Cmd::Undo, &ctx);
    assert_eq!(app.redo.len(), 1, "the fixture needs one redo entry");
    assert_eq!(pick_at(&mut app, &ctx, pos2(50., 20.)), Some(0));
    let steps = app.steps.len();
    let before = app.anns.clone();
    app.apply(Cmd::Stroke(2), &ctx);
    assert_eq!(app.steps.len(), steps, "S4: same value, no step");
    assert_eq!(app.redo.len(), 1, "S4: a no-op must not clear redo");
    assert_eq!(app.anns, before);
}

// ---------------------------------------------------------------------------
// S5 — editing the text of a picked annotation
// ---------------------------------------------------------------------------

fn text_ann() -> Ann {
    Ann::Text {
        pos: (30, 30),
        text: "hi".to_string(),
        color: [0, 0, 0, 255],
        size: 20,
    }
}

/// S5: Enter on a picked text opens the editor with the annotation's own text
/// in `text_buf`, focused, and without touching the history.
#[test]
fn s5_enter_on_a_picked_text_opens_a_prefilled_editor() {
    let (ctx, mut app) = with_anns(vec![text_ann()]);
    assert_eq!(pick_at(&mut app, &ctx, pos2(35., 40.)), Some(0));
    app.text_buf.clear();
    frame_with(
        &mut app,
        &ctx,
        vec![key_ev(Key::Enter, egui::Modifiers::NONE)],
    );
    assert_eq!(
        app.text_buf, "hi",
        "S5: the editor must open prefilled with the annotation's text"
    );
    assert!(
        app.focus_text || field_focused(&ctx),
        "S5: the editor opens with focus"
    );
    assert_eq!(app.steps.len(), 1, "S5: opening the editor is not an edit");
}

/// S5: a changed, non-empty text becomes exactly one step, the model carries
/// the new string and the selection box is recomputed from it.
#[test]
fn s5_committing_a_new_text_is_one_step_and_moves_the_selection_box() {
    let (ctx, mut app) = with_anns(vec![text_ann()]);
    let (lo0, hi0) = editor::bounds(&app.anns[0]);
    assert_eq!(pick_at(&mut app, &ctx, pos2(35., 40.)), Some(0));
    frame_with(
        &mut app,
        &ctx,
        vec![key_ev(Key::Enter, egui::Modifiers::NONE)],
    );
    assert_eq!(app.text_buf, "hi", "the editor has to be open first");
    app.text_buf = "шире".to_string();
    frame_with(
        &mut app,
        &ctx,
        vec![key_ev(Key::Enter, egui::Modifiers::NONE)],
    );
    match &app.anns[0] {
        Ann::Text { text, .. } => assert_eq!(text, "шире", "S5: the commit writes the new text"),
        other => panic!("expected text, got {other:?}"),
    }
    assert_eq!(
        app.steps.len(),
        2,
        "S5: a committed edit is exactly one step"
    );
    let (lo1, hi1) = editor::bounds(&app.anns[0]);
    assert_eq!((lo1.0, lo1.1), (lo0.0, lo0.1), "the anchor does not move");
    assert!(
        hi1.0 > hi0.0,
        "S5: the selection box is recomputed from the new text: {hi0:?} -> {hi1:?}"
    );
}

/// S5: unchanged text and blank text write no step; blank text keeps the old
/// string instead of erasing the annotation.
#[test]
fn s5_unchanged_or_blank_text_writes_no_step() {
    let (ctx, mut app) = with_anns(vec![text_ann()]);
    assert_eq!(pick_at(&mut app, &ctx, pos2(35., 40.)), Some(0));
    frame_with(
        &mut app,
        &ctx,
        vec![key_ev(Key::Enter, egui::Modifiers::NONE)],
    );
    assert_eq!(app.text_buf, "hi", "the editor has to be open first");
    // Unchanged.
    frame_with(
        &mut app,
        &ctx,
        vec![key_ev(Key::Enter, egui::Modifiers::NONE)],
    );
    assert_eq!(app.steps.len(), 1, "S5: unchanged text writes no step");
    // Blank.
    app.text_buf = "   ".to_string();
    frame_with(
        &mut app,
        &ctx,
        vec![key_ev(Key::Enter, egui::Modifiers::NONE)],
    );
    assert_eq!(app.steps.len(), 1, "S5: blank text writes no step");
    match &app.anns[0] {
        Ann::Text { text, .. } => assert_eq!(text, "hi", "S5: blank text keeps the old text"),
        other => panic!("expected text, got {other:?}"),
    }
    assert_eq!(app.anns.len(), 1, "the annotation is never dropped");
}

/// S5: typing and pressing Delete/Backspace inside the text field must never
/// reach the annotation journal — the field owns the keyboard while it is open.
#[test]
fn s5_editing_inside_the_text_field_never_deletes_or_moves_the_annotation() {
    let (ctx, mut app) = with_anns(vec![text_ann()]);
    let before = app.anns.clone();
    assert_eq!(pick_at(&mut app, &ctx, pos2(35., 40.)), Some(0));
    frame_with(
        &mut app,
        &ctx,
        vec![key_ev(Key::Enter, egui::Modifiers::NONE)],
    );
    let opened = field_focused(&ctx) || !app.text_buf.is_empty();
    for ev in [
        Event::Text("я".to_string()),
        key_ev(Key::Backspace, egui::Modifiers::NONE),
        key_ev(Key::Delete, egui::Modifiers::NONE),
    ] {
        frame_with(&mut app, &ctx, vec![ev]);
        assert_eq!(
            app.anns, before,
            "S5: input inside the field must not delete or move the annotation"
        );
        assert_eq!(app.steps.len(), 1, "S5: typing writes no journal step");
    }
    assert!(
        opened,
        "S5: the field never opened on the base, so this test only gets teeth once S5 exists"
    );
}

// ---------------------------------------------------------------------------
// S6 — Delete / Backspace remove the picked annotation
// ---------------------------------------------------------------------------

fn two_anns() -> (Context, App) {
    with_anns(vec![
        rect(20),
        Ann::Line {
            a: (100, 100),
            b: (200, 160),
            color: [0, 0, 0, 255],
            width: 3,
        },
    ])
}

/// S6: Delete removes the picked annotation as one `Step::Remove`, drops the
/// pick and clears redo; the export stops containing its ink (S10).
#[test]
fn s6_delete_removes_the_picked_annotation_in_one_step() {
    let (ctx, mut app) = two_anns();
    let pixels_before = app.image.as_ref().expect("preview").pixels.clone();
    let keeper = app.anns[1].clone();
    assert_eq!(pick_at(&mut app, &ctx, pos2(50., 20.)), Some(0));
    frame_with(
        &mut app,
        &ctx,
        vec![key_ev(Key::Delete, egui::Modifiers::NONE)],
    );
    assert_eq!(
        app.anns.len(),
        1,
        "S6: Delete removes the picked annotation"
    );
    assert_eq!(
        app.anns[0], keeper,
        "S6: the other annotation survives untouched"
    );
    assert_eq!(app.pick, None, "S6: the pick is cleared");
    assert_eq!(
        app.steps.len(),
        3,
        "S6: exactly one step (2 x Add + Remove)"
    );
    assert!(app.redo.is_empty(), "S6: removal clears redo");
    assert_ne!(
        app.image.as_ref().expect("preview").pixels,
        pixels_before,
        "S10: the export must lose the deleted ink"
    );
}

/// S6: Backspace is the second documented key for the same action.
#[test]
fn s6_backspace_removes_the_picked_annotation_in_one_step() {
    let (ctx, mut app) = two_anns();
    assert_eq!(pick_at(&mut app, &ctx, pos2(50., 20.)), Some(0));
    frame_with(
        &mut app,
        &ctx,
        vec![key_ev(Key::Backspace, egui::Modifiers::NONE)],
    );
    assert_eq!(app.anns.len(), 1, "S6: Backspace removes the pick too");
    assert_eq!(app.steps.len(), 3);
    assert_eq!(app.pick, None);
}

/// S6: only the bare key deletes. A modified Delete or a Delete with nothing
/// picked must leave the picture and the journal alone.
#[test]
fn s6_delete_with_a_modifier_or_without_a_pick_does_nothing() {
    let (ctx, mut app) = two_anns();
    assert_eq!(pick_at(&mut app, &ctx, pos2(50., 20.)), Some(0));
    for mods in [egui::Modifiers::CTRL, egui::Modifiers::ALT] {
        frame_with(&mut app, &ctx, vec![key_ev(Key::Delete, mods)]);
        assert_eq!(app.anns.len(), 2, "S6: a modified Delete must not delete");
        assert_eq!(app.steps.len(), 2, "S6: and must not write a step");
    }
    app.pick = None;
    frame_with(
        &mut app,
        &ctx,
        vec![key_ev(Key::Delete, egui::Modifiers::NONE)],
    );
    assert_eq!(app.anns.len(), 2, "S6: no pick, nothing to delete");
    assert_eq!(app.steps.len(), 2);
}

// ---------------------------------------------------------------------------
// S1 / S7 — the journal identifies annotations, not indices
// ---------------------------------------------------------------------------

/// S1 at the level the spec argues about: `Step::Move { idx }` is an index, so
/// after a middle removal it no longer finds its annotation and the undo is
/// silently dropped. The requirement is that a step resolves its target by id.
///
/// NOTE: this test names `Step::Move` on purpose; after 4c it has to be ported
/// to the id-based entry (see NOTES.md).
#[test]
fn s1_a_move_entry_must_survive_a_middle_removal() {
    let mk = |x: i32| Ann::Rect {
        a: (x, 0),
        b: (x + 40, 40),
        color: [0, 0, 0, 255],
        width: 3,
    };
    let mut anns = vec![mk(0), mk(100), mk(200)];
    let mut ids: Vec<AnnId> = vec![0, 1, 2];
    let mut undone = Vec::new();
    let moved = Step::Move {
        id: 2,
        dx: 5,
        dy: 0,
    };
    assert!(
        moved.replay(true, &mut anns, &mut ids, &mut undone),
        "forward move applies"
    );
    assert_eq!(editor::bounds(&anns[2]).0 .0, 205);
    // The user deletes the middle annotation (S6), so everything after it
    // shifts down by one: an index-based entry would now name nothing.
    anns.remove(1);
    ids.remove(1);
    assert!(
        moved.replay(false, &mut anns, &mut ids, &mut undone),
        "S1/S7: undo of a Move must still find its annotation after a middle removal"
    );
    assert_eq!(
        editor::bounds(&anns[1]).0 .0,
        200,
        "S1: undo must put the moved annotation back where it was"
    );
}

/// S7 end to end: delete the middle of three, undo, and the stack — order
/// included — must come back exactly, down to the exported pixels (S10).
#[test]
fn s7_undo_after_delete_restores_the_annotation_at_its_old_index() {
    let a = rect(10);
    let b = Ann::Rect {
        a: (20, 60),
        b: (80, 100),
        color: [0, 128, 0, 255],
        width: 3,
    };
    let c = Ann::Rect {
        a: (20, 110),
        b: (80, 150),
        color: [0, 0, 255, 255],
        width: 3,
    };
    let (ctx, mut app) = with_anns(vec![a.clone(), b.clone(), c.clone()]);
    let pixels_before = app.image.as_ref().expect("preview").pixels.clone();
    assert_eq!(
        pick_at(&mut app, &ctx, pos2(50., 60.)),
        Some(1),
        "the middle rectangle is picked by its top edge"
    );
    frame_with(
        &mut app,
        &ctx,
        vec![key_ev(Key::Delete, egui::Modifiers::NONE)],
    );
    assert_eq!(
        app.anns,
        vec![a.clone(), c.clone()],
        "the middle one is gone"
    );
    app.apply(Cmd::Undo, &ctx);
    assert_eq!(
        app.anns,
        vec![a.clone(), b.clone(), c.clone()],
        "S7: undo of a removal must reinsert at the old index, not append on top"
    );
    assert_eq!(
        app.image.as_ref().expect("preview").pixels,
        pixels_before,
        "S10: the restored picture must be byte-identical to the one before the delete"
    );
    app.apply(Cmd::Redo, &ctx);
    assert_eq!(app.anns, vec![a, c], "S7: redo removes it again");
}

/// S7: undo of a style edit restores the old style and the old pixels.
#[test]
fn s7_undo_of_a_style_edit_restores_the_old_style_and_pixels() {
    let (ctx, mut app) = with_anns(vec![rect(20)]);
    let pixels_before = app.image.as_ref().expect("preview").pixels.clone();
    assert_eq!(pick_at(&mut app, &ctx, pos2(50., 20.)), Some(0));
    app.apply(Cmd::Stroke(2), &ctx);
    match &app.anns[0] {
        Ann::Rect { width, .. } => assert_eq!(*width, 7, "the restyle has to happen first"),
        other => panic!("expected a rectangle, got {other:?}"),
    }
    assert_ne!(
        app.image.as_ref().expect("preview").pixels,
        pixels_before,
        "S10: a thicker frame paints different pixels"
    );
    app.apply(Cmd::Undo, &ctx);
    match &app.anns[0] {
        Ann::Rect { width, .. } => assert_eq!(*width, 3, "S7: undo restores the old thickness"),
        other => panic!("expected a rectangle, got {other:?}"),
    }
    assert_eq!(
        app.image.as_ref().expect("preview").pixels,
        pixels_before,
        "S7/S10: undo restores the old picture exactly"
    );
    app.apply(Cmd::Redo, &ctx);
    match &app.anns[0] {
        Ann::Rect { width, .. } => assert_eq!(*width, 7, "S7: redo applies the style again"),
        other => panic!("expected a rectangle, got {other:?}"),
    }
}

/// S7: undo of a text edit restores the previous string.
#[test]
fn s7_undo_of_a_text_edit_restores_the_old_text() {
    let (ctx, mut app) = with_anns(vec![text_ann()]);
    assert_eq!(pick_at(&mut app, &ctx, pos2(35., 40.)), Some(0));
    frame_with(
        &mut app,
        &ctx,
        vec![key_ev(Key::Enter, egui::Modifiers::NONE)],
    );
    assert_eq!(app.text_buf, "hi", "the editor has to be open first");
    app.text_buf = "bye".to_string();
    frame_with(
        &mut app,
        &ctx,
        vec![key_ev(Key::Enter, egui::Modifiers::NONE)],
    );
    match &app.anns[0] {
        Ann::Text { text, .. } => assert_eq!(text, "bye"),
        other => panic!("expected text, got {other:?}"),
    }
    app.apply(Cmd::Undo, &ctx);
    match &app.anns[0] {
        Ann::Text { text, .. } => assert_eq!(text, "hi", "S7: undo restores the old text"),
        other => panic!("expected text, got {other:?}"),
    }
    app.apply(Cmd::Redo, &ctx);
    match &app.anns[0] {
        Ann::Text { text, .. } => assert_eq!(text, "bye", "S7: redo re-applies the text"),
        other => panic!("expected text, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// S8 / S9 — tool switch and Escape
// ---------------------------------------------------------------------------

/// S8: switching tools drops the pick, keeps every recorded step, and cannot
/// turn a half-typed text into an annotation or a journal entry.
#[test]
fn s8_switching_tools_drops_the_pick_and_keeps_the_journal() {
    let (ctx, mut app) = with_anns(vec![text_ann(), rect(100)]);
    let before = app.anns.clone();
    assert_eq!(pick_at(&mut app, &ctx, pos2(35., 40.)), Some(0));
    app.text_buf = "недописанное".to_string();
    frame_with(&mut app, &ctx, vec![key_ev(Key::P, egui::Modifiers::NONE)]);
    assert_eq!(app.tool, Tool::Pen, "P still selects the pen");
    assert_eq!(app.pick, None, "S8: a tool switch drops the pick");
    assert_eq!(app.steps.len(), 2, "S8: recorded steps are not lost");
    assert_eq!(app.anns, before, "S8: no half state appears in the picture");
}

/// S9: Escape with a slide in flight cancels the slide, writes no step and
/// leaves the journal untouched.
#[test]
fn s9_escape_cancels_the_slide_and_writes_no_step() {
    let (ctx, mut app) = stage();
    app.sel = Some(app.bounds());
    app.tool = Tool::Rect;
    stroke_gesture(&mut app, &ctx, pos2(40., 40.), pos2(100., 100.));
    let base = app.anns.clone();
    app.tool = Tool::Move;
    app.press(pos2(40., 70.));
    assert_eq!(app.pick, Some(0));
    app.motion(pos2(70., 70.), &ctx);
    assert_ne!(app.anns, base, "the gesture has to move something first");
    frame_with(
        &mut app,
        &ctx,
        vec![key_ev(Key::Escape, egui::Modifiers::NONE)],
    );
    assert_eq!(app.anns, base, "S9: Escape puts the annotation back");
    assert!(app.moving.is_none(), "the slide is closed");
    assert_eq!(app.steps.len(), 1, "S9: a cancelled slide writes no step");
}

/// S9: with the text editor open, Escape closes the editor and must not
/// discard or commit anything.
#[test]
fn s9_escape_closes_the_text_editor_instead_of_dropping_the_edit() {
    let (ctx, mut app) = with_anns(vec![text_ann()]);
    let before = app.anns.clone();
    assert_eq!(pick_at(&mut app, &ctx, pos2(35., 40.)), Some(0));
    frame_with(
        &mut app,
        &ctx,
        vec![key_ev(Key::Enter, egui::Modifiers::NONE)],
    );
    assert_eq!(app.text_buf, "hi", "the editor has to be open first");
    app.text_buf = "правка".to_string();
    frame_with(
        &mut app,
        &ctx,
        vec![key_ev(Key::Escape, egui::Modifiers::NONE)],
    );
    assert!(
        !field_focused(&ctx) && !app.focus_text,
        "S9: Escape closes the text input"
    );
    assert_eq!(app.anns, before, "S9: closing the editor changes nothing");
    assert_eq!(app.steps.len(), 1, "S9: closing the editor writes no step");
}

// ---------------------------------------------------------------------------
// S12 — boundaries, empty stacks, repeated undo/redo
// ---------------------------------------------------------------------------

/// S12: undo past the empty journal and redo past the exhausted one.
#[test]
fn s12_undo_and_redo_past_the_ends_do_not_panic() {
    let (ctx, mut app) = stage();
    app.sel = Some(app.bounds());
    app.tool = Tool::Rect;
    stroke_gesture(&mut app, &ctx, pos2(20., 20.), pos2(80., 80.));
    stroke_gesture(&mut app, &ctx, pos2(100., 100.), pos2(160., 160.));
    assert_eq!(app.anns.len(), 2);
    for _ in 0..5 {
        app.apply(Cmd::Undo, &ctx);
    }
    assert!(app.anns.is_empty(), "undo stops at the empty journal");
    assert!(app.steps.is_empty());
    assert_eq!(app.redo.len(), 2, "no extra redo entries appear");
    for _ in 0..5 {
        app.apply(Cmd::Redo, &ctx);
    }
    assert_eq!(app.anns.len(), 2, "redo stops at the newest state");
    assert!(app.redo.is_empty());
    assert_eq!(
        app.steps.len(),
        2,
        "the journal has not grown by extra steps"
    );
}

/// S12: deleting the only annotation, then undo/redo around the empty stack.
#[test]
fn s12_delete_the_only_annotation_then_undo_and_redo() {
    let only = rect(20);
    let (ctx, mut app) = with_anns(vec![only.clone()]);
    let pixels = app.image.as_ref().expect("preview").pixels.clone();
    assert_eq!(pick_at(&mut app, &ctx, pos2(50., 20.)), Some(0));
    frame_with(
        &mut app,
        &ctx,
        vec![key_ev(Key::Delete, egui::Modifiers::NONE)],
    );
    assert!(
        app.anns.is_empty(),
        "S6/S12: the only annotation can be deleted"
    );
    assert!(app.image.is_none(), "an empty stack has no preview");
    app.apply(Cmd::Undo, &ctx);
    assert_eq!(app.anns, vec![only], "S12: undo restores it");
    assert_eq!(
        app.image.as_ref().expect("preview").pixels,
        pixels,
        "the restored frame is byte-identical"
    );
    for _ in 0..3 {
        app.apply(Cmd::Undo, &ctx);
        app.apply(Cmd::Redo, &ctx);
    }
    app.apply(Cmd::Redo, &ctx);
    assert!(app.anns.is_empty(), "S12: redo past the end is a no-op");
}

/// S12: delete every annotation one by one from the top, then undo the lot —
/// the original order has to come back.
#[test]
fn s12_deleting_every_annotation_in_order_is_safe_and_reversible() {
    let all = vec![rect(10), rect(60), rect(110)];
    let (ctx, mut app) = with_anns(all.clone());
    for expected in [2usize, 1, 0] {
        let y = 10. + 50. * expected as f32 + 2.;
        assert_eq!(
            pick_at(&mut app, &ctx, pos2(50., y)),
            Some(expected),
            "clicking the {expected}-th band picks it"
        );
        frame_with(
            &mut app,
            &ctx,
            vec![key_ev(Key::Delete, egui::Modifiers::NONE)],
        );
        assert_eq!(app.anns.len(), expected, "S12: one delete, one annotation");
    }
    assert!(app.anns.is_empty());
    for _ in 0..3 {
        app.apply(Cmd::Undo, &ctx);
    }
    assert_eq!(
        app.anns, all,
        "S12: undo restores every annotation in order"
    );
}

/// S12: i32 extremes must survive picking, sliding and undo/redo. The
/// annotations used here are the ones the exporter itself survives; the
/// stroke tools at these coordinates are covered by the known `draw_line`
/// defect test below.
#[test]
fn s12_i32_extremes_survive_slide_undo_and_redo() {
    let badge = Ann::Badge {
        pos: (i32::MAX, i32::MAX),
        number: 3,
        color: [255, 255, 255, 255],
    };
    let text = Ann::Text {
        pos: (i32::MIN, i32::MIN),
        text: "x".to_string(),
        color: [255, 255, 255, 255],
        size: 14,
    };
    let (ctx, mut app) = with_anns(vec![badge.clone(), text.clone()]);
    // A slide from the wall must not wrap or panic.
    app.pick = Some(0);
    app.moving = Some(Sliding {
        idx: 0,
        from: (0, 0),
        base: badge.clone(),
        dx: 0,
        dy: 0,
    });
    app.motion(pos2(239., 179.), &ctx);
    app.release(pos2(239., 179.), &ctx);
    assert_eq!(
        app.anns.len(),
        2,
        "a slide never adds or drops an annotation"
    );
    let (lo, hi) = editor::bounds(&app.anns[0]);
    assert!(
        lo.0 <= hi.0 && lo.1 <= hi.1,
        "bounds stay ordered: {lo:?}..{hi:?}"
    );
    // Undo/redo across the extremes.
    for _ in 0..4 {
        app.apply(Cmd::Undo, &ctx);
        app.apply(Cmd::Redo, &ctx);
    }
    assert_eq!(app.anns[1], text, "the untouched extreme text survives");
}

// ---------------------------------------------------------------------------
// S10 — the preview is the export
// ---------------------------------------------------------------------------

/// S10: whatever the editor shows must be exactly what the exporter produces,
/// after every kind of edit the base can already do.
#[test]
fn s10_the_preview_is_exactly_the_export() {
    let (ctx, mut app) = stage();
    app.sel = Some(app.bounds());
    let check = |app: &App, what: &str| {
        let m = app.area().expect("area");
        let expected = editor::rasterize(&app.cap.crop(m), m.width, m.height, &app.anns);
        match app.image.as_ref() {
            Some(img) => assert_eq!(img.pixels, expected, "S10: preview != export after {what}"),
            None => assert!(
                app.anns.is_empty(),
                "S10: {what} left annotations without a preview"
            ),
        }
    };
    app.tool = Tool::Pen;
    stroke_gesture(&mut app, &ctx, pos2(10., 10.), pos2(200., 150.));
    check(&app, "a pen stroke");
    app.tool = Tool::Rect;
    stroke_gesture(&mut app, &ctx, pos2(40., 40.), pos2(120., 120.));
    check(&app, "a rectangle");
    app.tool = Tool::Blur;
    stroke_gesture(&mut app, &ctx, pos2(60., 60.), pos2(160., 140.));
    check(&app, "a blur");
    app.tool = Tool::Move;
    app.press(pos2(40., 80.));
    app.motion(pos2(60., 90.), &ctx);
    app.release(pos2(60., 90.), &ctx);
    check(&app, "a slide");
    app.apply(Cmd::Undo, &ctx);
    check(&app, "undo");
    app.apply(Cmd::Redo, &ctx);
    check(&app, "redo");
}

// ---------------------------------------------------------------------------
// The i32-edge overflow in `editor::draw_line` used to be pinned as a defect
// ---------------------------------------------------------------------------

/// `draw_line` used to compute `x1 - x0` / `y1 - y0` in i32, which overflows
/// for endpoints a full i32 apart: a dev build with `overflow-checks` panicked
/// before painting a pixel. Slice ovf-2010 moved that arithmetic to i64 and
/// clipped the walk, so the stroke now paints the pixels it can reach.
#[cfg(debug_assertions)]
#[test]
fn draw_line_survives_endpoints_one_i32_apart() {
    let base = vec![255u8; 8 * 8 * 4];
    let line = Ann::Line {
        a: (i32::MIN, 3),
        b: (i32::MAX, 3),
        color: [0, 0, 0, 255],
        width: 1,
    };
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        editor::rasterize(&base, 8, 8, &[line])
    }))
    .expect("a stroke across the whole i32 range must not panic");
    // y = 3 crosses all eight columns of the tiny canvas.
    for x in 0..8usize {
        assert_eq!(&out[(3 * 8 + x) * 4..(3 * 8 + x) * 4 + 4], &[0, 0, 0, 255]);
    }
}

/// The same subtraction in `draw_ellipse_outline` (`a.0 + b.0`, `a.0 - b.0`)
/// and `draw_arrow` (`b.0 - a.0`) overflowed the same way.
#[cfg(debug_assertions)]
#[test]
fn outlines_and_arrows_survive_the_i32_edges() {
    let base = vec![255u8; 8 * 8 * 4];
    let anns = [
        Ann::Circle {
            a: (i32::MIN, i32::MIN),
            b: (i32::MAX, i32::MAX),
            color: [0, 0, 0, 255],
            width: 3,
        },
        Ann::Rect {
            a: (i32::MIN, i32::MIN),
            b: (i32::MAX, i32::MAX),
            color: [0, 0, 0, 255],
            width: 3,
        },
        Ann::Arrow {
            a: (i32::MIN, 3),
            b: (i32::MAX, 3),
            color: [0, 0, 0, 255],
            width: 3,
        },
    ];
    let mut panicked = Vec::new();
    for ann in anns.iter() {
        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            editor::rasterize(&base, 8, 8, std::slice::from_ref(ann))
        }));
        if out.is_err() {
            panicked.push(format!("{ann:?}"));
        }
    }
    assert!(
        panicked.is_empty(),
        "no stroke tool may panic at the i32 edges, panicked: {panicked:?}"
    );
}

// ---------------------------------------------------------------------------
// Review of the delivered 4c diff: a frame change has to carry the journals
// ---------------------------------------------------------------------------

/// Stage with the selection smaller than the virtual screen, so a frame change
/// has a non-zero delta to carry. Everything else stays as in `stage`.
fn shifted() -> (Context, App) {
    let ctx = Context::default();
    let app = App::new(
        &ctx,
        capture(Monitor {
            left: 0,
            top: 0,
            width: 240,
            height: 180,
        }),
        Config::default(),
        Locale::load("ru").unwrap(),
        Some(Monitor {
            left: 10,
            top: 10,
            width: 220,
            height: 160,
        }),
    );
    (ctx, app)
}

/// `shifted` for a hand-built stack. Unlike `with_anns` it keeps the selection
/// `App::new` handed out, because the whole point of this stage is that the
/// selection is smaller than the screen and a frame change moves the picture.
fn shifted_with(anns: Vec<Ann>) -> (Context, App) {
    let (ctx, mut app) = shifted();
    let ids: Vec<AnnId> = (0..anns.len() as AnnId).collect();
    app.steps = ids.iter().map(|&id| Step::Add { id }).collect();
    app.anns = anns;
    app.ids = ids;
    app.next_id = app.anns.len() as AnnId;
    app.refresh(&ctx);
    (ctx, app)
}

/// The two corners of a rectangle, as the picture shows them.
fn corners(a: &Ann) -> ((i32, i32), (i32, i32)) {
    match a {
        Ann::Rect { a, b, .. } => (*a, *b),
        other => panic!("a rectangle was expected, got {other:?}"),
    }
}

fn moved(c: ((i32, i32), (i32, i32)), dx: i32, dy: i32) -> ((i32, i32), (i32, i32)) {
    ((c.0 .0 + dx, c.0 .1 + dy), (c.1 .0 + dx, c.1 .1 + dy))
}

/// One frame carrying a press and the matching release of the same key.
///
/// The release matters: egui keeps `keys_down` across passes and rewrites
/// `repeat` to `!first_press` (`InputState::begin_pass`), so a test that sends
/// two presses of the same key in separate frames would have the second one
/// marked as a key-repeat and skipped by the app.
fn frame_key(app: &mut App, ctx: &Context, key: Key, modifiers: egui::Modifiers) {
    frame_with(
        app,
        ctx,
        vec![
            key_ev(key, modifiers),
            Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers,
            },
        ],
    );
}

fn ctrl_a(app: &mut App, ctx: &Context) {
    frame_key(app, ctx, Key::A, egui::Modifiers::CTRL);
}

fn ctrl_z(app: &mut App, ctx: &Context) {
    frame_key(app, ctx, Key::Z, egui::Modifiers::CTRL);
}

fn ctrl_shift_z(app: &mut App, ctx: &Context) {
    frame_key(
        app,
        ctx,
        Key::Z,
        egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
    );
}

/// The delete gesture, as the keyboard delivers it.
fn press_delete(app: &mut App, ctx: &Context) {
    frame_key(app, ctx, Key::Delete, egui::Modifiers::NONE);
}

/// MF-1a: Ctrl+A moves the whole picture, so a shape waiting in the journal for
/// its undo has to travel with it — an undo after a frame change must not put
/// the deleted shape back at the offset it had before.
#[test]
fn ctrl_a_carries_a_deleted_shape_with_the_frame() {
    let (ctx, mut app) = shifted_with(vec![rect(20), rect(60)]);
    let doomed = corners(&app.anns[1]);
    assert_eq!(
        pick_at(&mut app, &ctx, pos2(60., 70.)),
        Some(1),
        "the lower rectangle has to be pickable"
    );
    press_delete(&mut app, &ctx);
    assert_eq!(app.anns.len(), 1, "the pick has to be gone");
    let live_before = corners(&app.anns[0]);
    ctrl_a(&mut app, &ctx);
    let live_after = corners(&app.anns[0]);
    assert_ne!(
        live_before, live_after,
        "Ctrl+A has to move the picture on this stage"
    );
    let (dx, dy) = (
        live_after.0 .0 - live_before.0 .0,
        live_after.0 .1 - live_before.0 .1,
    );
    ctrl_z(&mut app, &ctx);
    assert_eq!(app.anns.len(), 2, "the undo has to restore the shape");
    assert_eq!(
        corners(&app.anns[1]),
        moved(doomed, dx, dy),
        "Ctrl+A must carry the removed shape in the journal too, or the undo \
         lands it at the offset it had before the frame moved"
    );
}

/// MF-1b: the same for the redo journal — a shape taken back with Redo after a
/// frame change has to be removed where the picture put it, and the undo of
/// that Redo has to restore it there.
#[test]
fn the_redo_journal_carries_a_removed_shape_across_a_frame_change() {
    let (ctx, mut app) = shifted_with(vec![rect(20)]);
    assert_eq!(pick_at(&mut app, &ctx, pos2(60., 30.)), Some(0));
    press_delete(&mut app, &ctx);
    assert_eq!(app.anns.len(), 0);
    ctrl_z(&mut app, &ctx);
    assert_eq!(app.anns.len(), 1, "the undo has to restore it");
    assert_eq!(app.redo.len(), 1, "the redo journal has to hold the delete");
    let live = corners(&app.anns[0]);
    ctrl_a(&mut app, &ctx);
    let after = corners(&app.anns[0]);
    assert_ne!(live, after, "Ctrl+A has to move the picture here");
    ctrl_shift_z(&mut app, &ctx);
    assert_eq!(app.anns.len(), 0, "the redo has to take it away again");
    ctrl_z(&mut app, &ctx);
    assert_eq!(app.anns.len(), 1, "the undo has to bring it back");
    assert_eq!(
        corners(&app.anns[0]),
        after,
        "the shape stored in the redo journal must have travelled with the frame"
    );
}

/// MF-2: a palette click while a pick without a colour field is selected must
/// change nothing at all — not the annotation, not the journal, and not the
/// colour the next gesture would draw (SPEC 4c S3).
#[test]
fn a_palette_click_on_a_pick_without_a_colour_changes_nothing() {
    let (ctx, mut app) = with_anns(vec![
        Ann::Blur {
            level: 1,
            a: (20, 20),
            b: (80, 60),
        },
        Ann::Pixelate {
            level: 1,
            a: (90, 20),
            b: (150, 60),
        },
    ]);
    app.color = [10, 20, 30, 255];
    assert_eq!(
        pick_at(&mut app, &ctx, pos2(50., 40.)),
        Some(0),
        "the mosaic has to be pickable inside its box"
    );
    let before = (app.color, app.steps.len(), app.redo.len(), app.anns.clone());
    app.choose_color([255, 230, 0, 255], &ctx);
    assert_eq!(
        (app.color, app.steps.len(), app.redo.len(), app.anns),
        before,
        "a blur or a mosaic has no colour: the palette must leave everything alone"
    );
    // The same click on a kind that does have a colour still repaints it.
    let (ctx, mut app) = with_anns(vec![rect(20)]);
    app.color = [10, 20, 30, 255];
    assert_eq!(pick_at(&mut app, &ctx, pos2(50., 20.)), Some(0));
    app.choose_color([255, 230, 0, 255], &ctx);
    assert_eq!(
        app.color,
        [255, 230, 0, 255],
        "the next gesture has to draw the colour just chosen"
    );
    match &app.anns[0] {
        Ann::Rect { color, .. } => assert_eq!(*color, [255, 230, 0, 255]),
        other => panic!("a rectangle was expected, got {other:?}"),
    }
    assert_eq!(app.steps.len(), 2, "the repaint is exactly one more step");
}
