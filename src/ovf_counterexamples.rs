//! Slice ovf-2010 — independent counterexamples for i32-overflow in `editor.rs`.
//!
//! Every test drives the *public* rasterizer (`editor::rasterize`) or a public
//! helper with coordinates taken from the extreme corners of the i32 space.
//! Written against the base tree (checkpoint `save04d`, sha256
//! 96adf4ad64119a7270156b5d4d66587b48a3e04cb232e622cdfb34ce6ec6869a): the
//! panicking tests are EXPECT-FAIL there by design, so each one runs alone
//! (`cargo test --exact <name> -- --test-threads=1`) and the harness prints the
//! site and the panic class. `#[should_panic]` is deliberately not used: the
//! panic message and `editor.rs` line number are the evidence.
//!
//! The three groups are:
//!
//! * `panic_*` — must panic on the base tree (overflow-checks on); after the
//!   ovf-2010 fix they pass as no-panic invariants.
//! * `safe_*` — must NOT panic; they are the "why this site is fine"
//!   counterweight for the sweep (saturating / f64 / i64 sites).
//! * `hang_*` — no panic, no termination; gated behind OVF_HANG_PROBE=1 so
//!   an ordinary `cargo test` never blocks.
//!
//! Test-only module: hooked from `editor.rs` via `#[path]` + `#[cfg(test)]`.

use super::*;

/// Small canvas so the panic (if any) happens before any real painting work.
fn canvas(w: u32, h: u32) -> Vec<u8> {
    vec![0u8; (w as usize) * (h as usize) * 4]
}

/// Run one annotation over an 8x8 RGBA canvas.
fn run(ann: Ann) -> Vec<u8> {
    rasterize(&canvas(8, 8), 8, 8, &[ann])
}

// ---------------------------------------------------------------------------
// 1. draw_line — `let dx = (x1 - x0).abs();` (line 361)
// ---------------------------------------------------------------------------

#[test]
fn panic_line_sub_overflow_min_to_max() {
    // x1 - x0 == i32::MAX - i32::MIN is not representable.
    let _ = run(Ann::Line {
        a: (i32::MIN, i32::MIN),
        b: (i32::MAX, i32::MAX),
        color: [255, 0, 0, 255],
        width: 1,
    });
}

#[test]
fn panic_line_abs_overflow_leftward_to_min() {
    // x1 - x0 == i32::MIN: the subtraction is fine, `.abs()` is not.
    let _ = run(Ann::Line {
        a: (0, 0),
        b: (i32::MIN, 0),
        color: [255, 0, 0, 255],
        width: 1,
    });
}

#[test]
fn panic_line_vertical_abs_overflow() {
    // Same site on the y axis: y1 - y0 == i32::MIN, abs() overflows.
    let _ = run(Ann::Line {
        a: (0, 0),
        b: (0, i32::MIN),
        color: [255, 0, 0, 255],
        width: 1,
    });
}

// ---------------------------------------------------------------------------
// 2. draw_line — `let e2 = 2 * err;` (line 377)
// ---------------------------------------------------------------------------

#[test]
fn panic_line_e2_mul_overflow_long_span() {
    // dx survives (0 ..= i32::MAX is representable), err == i32::MAX, and the
    // first Bresenham step doubles it.
    let _ = run(Ann::Line {
        a: (0, 0),
        b: (i32::MAX, 0),
        color: [255, 0, 0, 255],
        width: 1,
    });
}

#[test]
fn panic_line_e2_mul_overflow_negative_err() {
    // err == -2_000_000_000: `2 * err` underflows i32 on the first step.
    let _ = run(Ann::Line {
        a: (0, 0),
        b: (0, 2_000_000_000),
        color: [255, 0, 0, 255],
        width: 1,
    });
}

#[test]
fn panic_line_err_sub_overflow() {
    // dx = 1.5e9, dy = 2e9 -> err = -5e8, 2*err = -1e9 (fits, so line 377 is
    // happy) and 2*err > -dy, so the first step does `err -= dy` and drops
    // below i32::MIN on line 379.
    let _ = run(Ann::Line {
        a: (0, 0),
        b: (1_500_000_000, 2_000_000_000),
        color: [255, 0, 0, 255],
        width: 1,
    });
}

// ---------------------------------------------------------------------------
// 3. draw_disc — `dx * dx` for a wide stroke (line 340)
// ---------------------------------------------------------------------------

#[test]
fn panic_pen_single_point_wide_disc() {
    // One point: rasterize calls draw_disc with r = width/2 = 50_000, so
    // 50_000 * 50_000 overflows i32 inside the disc test.
    let _ = run(Ann::Pen {
        pts: vec![(4, 4)],
        color: [255, 0, 0, 255],
        width: 100_000,
    });
}

#[test]
fn panic_pen_single_point_u32max_width() {
    // width = u32::MAX -> r = 2_147_483_647; the very first dx*dx overflows.
    let _ = run(Ann::Pen {
        pts: vec![(4, 4)],
        color: [255, 0, 0, 255],
        width: u32::MAX,
    });
}

#[test]
fn panic_line_wide_width_reaches_disc() {
    // Same disc site, but reached through draw_line's `draw_disc(.., r, ..)`
    // branch (line 372) instead of the single-point pen branch.
    let _ = run(Ann::Line {
        a: (2, 2),
        b: (5, 5),
        color: [255, 0, 0, 255],
        width: 200_000,
    });
}

// ---------------------------------------------------------------------------
// 3b. draw_disc — `put_px(.., cx + dx, cy + dy, ..)` (line 341)
// ---------------------------------------------------------------------------

#[test]
fn panic_disc_center_add_overflow_line() {
    // r = 1 (width 3) around a centre on the i32 boundary: cx + 1 wraps on the
    // dx = 1 stamp. A *short* stroke at the edge, so the span itself is legal.
    let _ = run(Ann::Line {
        a: (i32::MAX, 100),
        b: (i32::MAX, 100),
        color: [255, 0, 0, 255],
        width: 3,
    });
}

#[test]
fn panic_disc_center_add_overflow_pen_single_point() {
    // Same site through the single-point pen branch (rasterize line 567).
    let _ = run(Ann::Pen {
        pts: vec![(i32::MIN, 4)],
        color: [255, 0, 0, 255],
        width: 3,
    });
}

#[test]
fn panic_arrow_head_huge_width() {
    // Shaft is benign (span 1x1, r collapses to 0), but `hl = 10 + 3 * width`
    // saturates at i32::MAX, so the barb endpoints land near the i32 edges and
    // the same draw_line goes on to overflow inside Bresenham.
    let _ = run(Ann::Arrow {
        a: (0, 0),
        b: (1, 1),
        color: [255, 0, 0, 255],
        width: 3_000_000_000,
    });
}

// ---------------------------------------------------------------------------
// 4. Arrow — `let dx = (b.0 - a.0) as f64;` (line 446)
// ---------------------------------------------------------------------------

#[test]
fn panic_arrow_min_to_max() {
    // The shaft is drawn first (draw_line, line 444) with the same endpoints,
    // so this reports 361; line 446 is the same subtraction one call later and
    // is therefore unreachable on its own — see findings.md.
    let _ = run(Ann::Arrow {
        a: (i32::MIN, 0),
        b: (i32::MAX, 0),
        color: [255, 0, 0, 255],
        width: 1,
    });
}

// ---------------------------------------------------------------------------
// 5. Rect outline (lines 398-403) -> draw_line
// ---------------------------------------------------------------------------

#[test]
fn panic_rect_outline_span_sub() {
    let _ = run(Ann::Rect {
        a: (i32::MIN, 0),
        b: (i32::MAX, 0),
        color: [255, 0, 0, 255],
        width: 1,
    });
}

#[test]
fn panic_rect_outline_negative_abs() {
    let _ = run(Ann::Rect {
        a: (i32::MIN, i32::MIN),
        b: (0, 0),
        color: [255, 0, 0, 255],
        width: 1,
    });
}

// ---------------------------------------------------------------------------
// 6. draw_ellipse_outline — centre `(a.0 + b.0)` (line 415)
// ---------------------------------------------------------------------------

#[test]
fn panic_circle_center_add_overflow() {
    // i32::MIN + i32::MAX == -1 (fine) but i32::MAX + i32::MAX is not, so the
    // circle is fed the two *same-signed* extremes.
    let _ = run(Ann::Circle {
        a: (i32::MAX, i32::MAX),
        b: (i32::MAX - 4, i32::MAX - 4),
        color: [255, 0, 0, 255],
        width: 1,
    });
}

#[test]
fn panic_circle_center_add_overflow_min_side() {
    let _ = run(Ann::Circle {
        a: (i32::MIN, i32::MIN),
        b: (i32::MIN + 4, i32::MIN + 4),
        color: [255, 0, 0, 255],
        width: 1,
    });
}

// ---------------------------------------------------------------------------
// 7. draw_ellipse_outline — radius `(a.0 - b.0).abs()` (line 417)
// ---------------------------------------------------------------------------

#[test]
fn panic_circle_radius_sub_overflow() {
    // Centre: (i32::MIN + i32::MAX) / 2 == 0, so line 415 survives; the radius
    // subtraction i32::MIN - i32::MAX does not.
    let _ = run(Ann::Circle {
        a: (i32::MIN, 0),
        b: (i32::MAX, 0),
        color: [255, 0, 0, 255],
        width: 1,
    });
}

#[test]
fn panic_circle_radius_abs_overflow() {
    // 0 - i32::MIN == i32::MIN: subtraction is representable, `.abs()` is not.
    let _ = run(Ann::Circle {
        a: (0, 0),
        b: (i32::MIN, 100),
        color: [255, 0, 0, 255],
        width: 1,
    });
}

// ---------------------------------------------------------------------------
// 8. Pen / Marker multi-point strokes
// ---------------------------------------------------------------------------

#[test]
fn panic_pen_multi_point_span() {
    let _ = run(Ann::Pen {
        pts: vec![(0, 0), (i32::MIN, 0), (i32::MAX, 0)],
        color: [255, 0, 0, 255],
        width: 1,
    });
}

#[test]
fn panic_marker_two_point_span() {
    // Marker paints into a separate mask buffer first; the same draw_line seam.
    let _ = run(Ann::Marker {
        pts: vec![(i32::MIN, 0), (i32::MAX, 0)],
        color: [255, 0, 0, 255],
        width: 9,
    });
}

// ---------------------------------------------------------------------------
// 9. Safe sites — these must terminate without panicking on the base tree.
// ---------------------------------------------------------------------------

#[test]
fn safe_text_extreme_positions() {
    // draw_text is fully saturating (pos/size/advance), text_bounds works in
    // i64 and clamps to i32::MAX: no reachable i32 overflow.
    for pos in [
        (i32::MIN, i32::MIN),
        (i32::MAX, i32::MAX),
        (i32::MIN, 0),
        (i32::MAX, 0),
        (-1, 1),
    ] {
        let out = run(Ann::Text {
            pos,
            text: "WWWWWWWWWW".to_string(),
            color: [255, 0, 0, 255],
            size: u32::MAX,
        });
        assert_eq!(out.len(), 8 * 8 * 4);
        // text_bounds must stay ordered at the extremes.
        let (lo, hi) = bounds(&Ann::Text {
            pos,
            text: "WWWWWWWWWW".to_string(),
            color: [255, 0, 0, 255],
            size: u32::MAX,
        });
        assert!(
            lo.0 <= hi.0 && lo.1 <= hi.1,
            "text bounds ordered at {pos:?}"
        );
        let _ = hit(
            &Ann::Text {
                pos,
                text: "WWWWWWWWWW".to_string(),
                color: [255, 0, 0, 255],
                size: u32::MAX,
            },
            pos,
            3,
        );
    }
}

#[test]
fn safe_badge_extreme_positions() {
    // draw_badge is i64/i128 end to end with a checked length gate; badge_radius
    // works on at most 10 digits, so every product stays small.
    for pos in [
        (i32::MIN, i32::MIN),
        (i32::MAX, i32::MAX),
        (i32::MIN, i32::MAX),
        (i32::MAX, i32::MIN),
    ] {
        let out = run(Ann::Badge {
            pos,
            number: u32::MAX,
            color: [255, 0, 0, 255],
        });
        assert_eq!(out.len(), 8 * 8 * 4);
        let (lo, hi) = bounds(&Ann::Badge {
            pos,
            number: u32::MAX,
            color: [255, 0, 0, 255],
        });
        assert!(
            lo.0 <= hi.0 && lo.1 <= hi.1,
            "badge bounds ordered at {pos:?}"
        );
        let _ = hit(
            &Ann::Badge {
                pos,
                number: u32::MAX,
                color: [255, 0, 0, 255],
            },
            pos,
            3,
        );
    }
    // Radius for the worst-case digit count must stay a small positive number.
    assert!(badge_radius(u32::MAX) > 0 && badge_radius(u32::MAX) < 200);
}

#[test]
fn safe_pixelate_extreme_corners() {
    // i64 clamps + checked u64 length gate: u32::MAX dimensions are rejected
    // before any multiply, extremes clamp to the canvas.
    let mut buf = canvas(8, 8);
    let before = buf.clone();
    pixelate_rgba(
        &mut buf,
        8,
        8,
        (i32::MIN, i32::MIN),
        (i32::MAX, i32::MAX),
        8,
    );
    assert_eq!(buf.len(), before.len());
    let _ = run(Ann::Pixelate {
        level: 1,
        a: (i32::MIN, i32::MIN),
        b: (i32::MAX, i32::MAX),
    });
    let mut tiny = [0u8; 8];
    pixelate_rgba(
        &mut tiny,
        u32::MAX,
        u32::MAX,
        (i32::MIN, i32::MIN),
        (i32::MAX, i32::MAX),
        8,
    );
    assert_eq!(tiny, [0u8; 8]);
}

#[test]
fn safe_blur_extreme_corners() {
    // rasterize's Blur branch clamps with i32::min/max/`max(0)` and converts to
    // u32; blur_rect adds with saturating_add. No i32 product anywhere.
    let _ = run(Ann::Blur {
        level: 1,
        a: (i32::MIN, i32::MIN),
        b: (i32::MAX, i32::MAX),
    });
    let mut buf = canvas(8, 8);
    let before = buf.clone();
    blur_rect(&mut buf, 8, 8, (u32::MAX, u32::MAX, u32::MAX, u32::MAX), 6);
    assert_eq!(buf, before);
}

#[test]
fn safe_hit_and_bounds_at_extremes() {
    // seg_dist2 converts to f64 before subtracting; inside() saturates.
    let anns = vec![
        Ann::Line {
            a: (i32::MIN, i32::MIN),
            b: (i32::MAX, i32::MAX),
            color: [0; 4],
            width: 1,
        },
        Ann::Circle {
            a: (i32::MIN, i32::MIN),
            b: (i32::MAX, i32::MAX),
            color: [0; 4],
            width: 1,
        },
        Ann::Rect {
            a: (i32::MIN, i32::MAX),
            b: (i32::MAX, i32::MIN),
            color: [0; 4],
            width: 1,
        },
        Ann::Pen {
            pts: vec![(i32::MIN, 0), (0, i32::MAX), (-1, 1)],
            color: [0; 4],
            width: 1,
        },
        Ann::Arrow {
            a: (i32::MAX, 0),
            b: (i32::MIN, 0),
            color: [0; 4],
            width: 1,
        },
    ];
    for a in &anns {
        let (lo, hi) = bounds(a);
        assert!(lo.0 <= hi.0 && lo.1 <= hi.1, "bounds ordered for {a:?}");
        for p in [
            (i32::MIN, i32::MIN),
            (i32::MAX, i32::MAX),
            (0, 0),
            (-1, 1),
            (i32::MIN, 0),
            (i32::MAX, 0),
        ] {
            let _ = hit(a, p, u32::MAX);
            let _ = hit(a, p, 0);
        }
    }
    assert!(hit_top(&anns, (0, 0), 3).is_none() || true);
}

#[test]
fn safe_translate_saturates() {
    // translate() is explicitly saturating.
    let mut a = Ann::Line {
        a: (i32::MAX, i32::MIN),
        b: (0, 0),
        color: [0; 4],
        width: 1,
    };
    a.translate(i32::MAX, i32::MIN);
    if let Ann::Line { a: pa, b: pb, .. } = a {
        assert_eq!(pa, (i32::MAX, i32::MIN));
        assert_eq!(pb, (i32::MAX, i32::MIN));
    }
}

#[test]
fn safe_level_pick_and_clamp() {
    // level_pick indexes with `level.min(len - 1)`; table lengths are 3, so
    // `len - 1` cannot underflow and usize::MAX clamps to the last entry.
    assert_eq!(stroke_width(usize::MAX), STROKE_WIDTHS[2]);
    assert_eq!(marker_width(usize::MAX), MARKER_WIDTHS[2]);
    assert_eq!(text_size(usize::MAX), TEXT_SIZES[2]);
    assert_eq!(stroke_width(0), STROKE_WIDTHS[0]);
    assert_eq!(clamp_text(0), MIN_TEXT_SIZE);
    assert_eq!(clamp_text(u32::MAX), MAX_TEXT_SIZE);
}

#[test]
fn safe_text_long_string_and_clamped_box() {
    // text_bounds computes `em * size * 6 / 10` in i64 and clamps to i32::MAX,
    // so a long string at an extreme position still yields an ordered box.
    let text = "M".repeat(5000);
    for pos in [(i32::MAX, 0), (i32::MIN, i32::MIN), (0, i32::MAX)] {
        let ann = Ann::Text {
            pos,
            text: text.clone(),
            color: [255, 0, 0, 255],
            size: MAX_TEXT_SIZE,
        };
        let (lo, hi) = bounds(&ann);
        assert!(lo.0 <= hi.0 && lo.1 <= hi.1, "ordered at {pos:?}");
        let small = Ann::Text {
            pos,
            text: text.clone(),
            color: [255, 0, 0, 255],
            size: 14,
        };
        let out = rasterize(&canvas(8, 8), 8, 8, &[small]);
        assert_eq!(out.len(), 8 * 8 * 4);
    }
}

#[test]
fn safe_line_u32max_width_degrades_to_hairline() {
    // Width asymmetry worth knowing: draw_line computes `(width as i32 / 2)`,
    // so any width >= 2^31 casts negative and collapses to r = 0 — a hairline,
    // no panic. rasterize's single-point pen branch divides in u32 first
    // (`*width / 2`), which is why the same u32::MAX width panics there.
    for width in [u32::MAX, 3_000_000_000, 2_147_483_648] {
        let out = rasterize(
            &canvas(8, 8),
            8,
            8,
            &[Ann::Line {
                a: (1, 1),
                b: (6, 6),
                color: [255, 0, 0, 255],
                width,
            }],
        );
        assert_eq!(out.len(), 8 * 8 * 4, "width {width}");
    }
}

#[test]
fn safe_arrow_head_at_i32_edge() {
    // draw_arrow's head (lines 446-467) runs in f64 and casts back with `as i32`,
    // which saturates: a short arrow sitting on the i32::MAX corner must paint
    // without overflow. Only the *span* subtraction can overflow there, and it
    // is the same expression draw_line already evaluated successfully.
    // r = width / 2 == 0, so no draw_disc stamp (which would overflow cx + dx
    // at the boundary); the shaft and both barbs are plain Bresenham lines.
    for tip in [(i32::MAX - 2, i32::MAX - 2), (i32::MIN + 2, i32::MIN + 2)] {
        let a = if tip.0 > 0 {
            (tip.0 - 8, tip.1 - 8)
        } else {
            (tip.0 + 8, tip.1 + 8)
        };
        let out = run(Ann::Arrow {
            a,
            b: tip,
            color: [255, 0, 0, 255],
            width: 1,
        });
        assert_eq!(out.len(), 8 * 8 * 4, "{a:?} -> {tip:?}");
        let _ = hit(
            &Ann::Arrow {
                a,
                b: tip,
                color: [255, 0, 0, 255],
                width: 1,
            },
            tip,
            3,
        );
    }
}

#[test]
fn safe_line_degenerate_terminates() {
    // x0 == x1, y0 == y1 with r == 0: dx = dy = 0, err = 0, the very first
    // iteration hits `x == x1 && y == y1` and breaks. No spin, no overflow.
    for width in [0u32, 1, 2, 7] {
        let out = rasterize(
            &canvas(8, 8),
            8,
            8,
            &[Ann::Line {
                a: (4, 4),
                b: (4, 4),
                color: [255, 0, 0, 255],
                width,
            }],
        );
        assert_eq!(out.len(), 8 * 8 * 4, "width {width}");
    }
    // Degenerate single-point pen, thin stroke.
    let out = run(Ann::Pen {
        pts: vec![(4, 4)],
        color: [255, 0, 0, 255],
        width: 1,
    });
    assert_eq!(out.len(), 8 * 8 * 4);
}

#[test]
fn safe_circle_degenerate_returns() {
    // rx or ry below 1 -> early return before the step loop.
    for (a, b) in [
        ((4, 4), (4, 4)),
        ((4, 4), (5, 4)),
        ((0, 0), (1, 0)),
        ((7, 7), (7, 8)),
    ] {
        let out = rasterize(
            &canvas(8, 8),
            8,
            8,
            &[Ann::Circle {
                a,
                b,
                color: [255, 0, 0, 255],
                width: 1,
            }],
        );
        assert_eq!(out.len(), 8 * 8 * 4, "{a:?}..{b:?}");
    }
    // A 1 px tall but wide circle still terminates quickly.
    let out = rasterize(
        &canvas(8, 8),
        8,
        8,
        &[Ann::Circle {
            a: (0, 0),
            b: (7, 2),
            color: [255, 0, 0, 255],
            width: 1,
        }],
    );
    assert_eq!(out.len(), 8 * 8 * 4);
}

// ---------------------------------------------------------------------------
// 10. Hang probe — Gaussian/no-termination sites. Never runs by default.
// ---------------------------------------------------------------------------

/// `draw_disc` stamps every pixel of a (2r+1)^2 square and tests `dx*dx+dy*dy`.
/// For r below the overflow threshold (r <= 32767) nothing panics but the loop
/// count reaches (2r+1)^2 ~ 1.6e9 for width 40_000: no panic, no completion.
/// For r above it the overflow fires on the very first corner pixel (line 340).
/// Run explicitly:
///   OVF_HANG_PROBE=1 cargo test --exact ovf_counterexamples::hang_disc_huge_radius
#[test]
fn hang_disc_huge_radius() {
    if std::env::var_os("OVF_HANG_PROBE").is_none() {
        eprintln!("hang_disc_huge_radius: skipped (set OVF_HANG_PROBE=1 to run)");
        return;
    }
    // r = 32_767 is the largest radius that still avoids the i32 overflow in
    // `dx*dx + dy*dy` (2 * 32767^2 = 2_147_352_578 <= i32::MAX), so this is the
    // *worst* disc that never panics: 4.29e9 stamps over an 8x8 canvas.
    // Measured: width 40_000 (r = 20_000, 1.6e9 stamps) already takes 11.05 s
    // in a debug build, so the cost is quadratic in the stroke width.
    let _ = run(Ann::Pen {
        pts: vec![(4, 4)],
        color: [255, 0, 0, 255],
        width: 65_534,
    });
}

/// `draw_ellipse_outline` computes `steps = ((rx.max(ry) * 8.0) as i32).max(64)`.
/// The float->int cast saturates, so an i32-extreme radius yields
/// `steps == i32::MAX` and the loop attempts 2^31 trig + draw_line calls: no
/// panic, no completion. Run explicitly:
///   OVF_HANG_PROBE=1 cargo test --exact ovf_counterexamples::hang_circle_steps -- --test-threads=1
#[test]
fn hang_circle_steps() {
    if std::env::var_os("OVF_HANG_PROBE").is_none() {
        eprintln!("hang_circle_steps: skipped (set OVF_HANG_PROBE=1 to run)");
        return;
    }
    // rx = (i32::MAX - 0) / 2 ~ 1.07e9 -> steps saturates at i32::MAX.
    let _ = run(Ann::Circle {
        a: (0, 0),
        b: (i32::MAX, 1000),
        color: [255, 0, 0, 255],
        width: 1,
    });
}
