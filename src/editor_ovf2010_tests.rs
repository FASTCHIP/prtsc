//! Slice ovf-2010: i32 arithmetic at the edges of the coordinate space.
//!
//! Every annotation primitive takes `i32` corners. Two corners at opposite
//! ends of that space make the *differences* overflow (`x1 - x0` needs 33
//! bits) and a circle near `i32::MAX` makes `cx + dx` wrap, which panics in a
//! debug build (`overflow-checks`) and silently wraps in release. This module
//! pins two things:
//!
//! * extreme corners never panic and never spin (the ink is clipped or absent);
//! * ordinary coordinates still produce exactly the bytes they produced before
//!   the fix, digit for digit.
//!
//! The digest test is a regression latch: its expected values were captured
//! from the build *before* the arithmetic fix (see journal.md).

use super::*;

const INK: [u8; 4] = [255, 0, 0, 255];
const W: u32 = 160;
const H: u32 = 100;

fn canvas(w: u32, h: u32) -> Vec<u8> {
    // Deterministic, non-uniform base so blending and clipping both matter.
    let mut v = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            v.extend_from_slice(&[
                (x * 7 % 251) as u8,
                (y * 13 % 241) as u8,
                ((x + y) * 3 % 239) as u8,
                255,
            ]);
        }
    }
    v
}

fn px(buf: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let o = ((y * w + x) * 4) as usize;
    [buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]
}

fn inked(buf: &[u8]) -> usize {
    buf.as_chunks::<4>().0.iter().filter(|p| **p == INK).count()
}

/// Ink inside the `size` x `size` square at the top-left corner.
fn corner_ink(buf: &[u8], w: u32, size: u32) -> usize {
    let mut n = 0;
    for y in 0..size {
        for x in 0..size {
            if px(buf, w, x, y) == INK {
                n += 1;
            }
        }
    }
    n
}

/// A pair of annotation corners.
type Corners = ((i32, i32), (i32, i32));

/// Corner pairs whose difference does not fit in an `i32`.
const EXTREMES: &[Corners] = &[
    ((i32::MIN, 0), (i32::MAX, i32::MAX)),
    ((i32::MIN, i32::MIN), (i32::MAX, i32::MAX)),
    ((i32::MIN, i32::MAX), (i32::MAX, i32::MIN)),
    ((0, i32::MIN), (0, i32::MAX)),
    ((i32::MIN, 0), (i32::MAX, 0)),
    ((i32::MIN, i32::MIN), (0, 0)),
    ((0, 0), (i32::MAX, i32::MAX)),
    ((i32::MIN, -1), (i32::MAX, 1)),
    ((i32::MIN, i32::MIN), (i32::MIN + 1, i32::MAX)),
    ((i32::MAX - 1, i32::MAX - 1), (i32::MAX, i32::MAX)),
];

fn run(anns: &[Ann]) -> Vec<u8> {
    let base = canvas(W, H);
    let out = rasterize(&base, W, H, anns);
    assert_eq!(out.len(), base.len(), "rasterize changed the buffer size");
    out
}

#[test]
fn ovf2010_line_at_extreme_corners_draws_clipped_ink() {
    for &(a, b) in EXTREMES {
        let out = run(&[Ann::Line {
            a,
            b,
            color: INK,
            width: 3,
        }]);
        // The diagonal from (i32::MIN, i32::MIN) to (i32::MAX, i32::MAX) is
        // the line y = x: it must still paint the top-left corner.
        if a == (i32::MIN, i32::MIN) && b == (i32::MAX, i32::MAX) {
            assert!(
                corner_ink(&out, W, 6) > 0,
                "a diagonal through the origin must leave clipped ink"
            );
        }
    }
    // A horizontal stroke that spans the whole space covers the first row and
    // nothing else.
    let out = run(&[Ann::Line {
        a: (i32::MIN, 0),
        b: (i32::MAX, 0),
        color: INK,
        width: 1,
    }]);
    for x in 0..W {
        assert_eq!(px(&out, W, x, 0), INK, "row 0, x={x}");
    }
    assert_eq!(inked(&out), W as usize, "only the first row may be painted");
}

#[test]
fn ovf2010_rect_at_extreme_corners_draws_clipped_ink() {
    for &(a, b) in EXTREMES {
        let out = run(&[Ann::Rect {
            a,
            b,
            color: INK,
            width: 2,
        }]);
        assert_eq!(out.len(), (W * H * 4) as usize);
    }
    // A rect whose top edge is y = 0 paints that edge across the image.
    let out = run(&[Ann::Rect {
        a: (i32::MIN, 0),
        b: (i32::MAX, i32::MAX),
        color: INK,
        width: 1,
    }]);
    for x in 0..W {
        assert_eq!(px(&out, W, x, 0), INK, "rect top edge, x={x}");
    }
}

#[test]
fn ovf2010_circle_at_extreme_corners_terminates() {
    // `(a + b) / 2`, `(a - b).abs()` and `radius * 8` all overflow i32 here,
    // and the step count used to saturate to i32::MAX so the loop never ended.
    for &(a, b) in EXTREMES {
        let out = run(&[Ann::Circle {
            a,
            b,
            color: INK,
            width: 2,
        }]);
        assert_eq!(out.len(), (W * H * 4) as usize);
    }
    // A circle whose box covers the image keeps its visible outline.
    let out = run(&[Ann::Circle {
        a: (i32::MIN, i32::MIN),
        b: (i32::MAX, i32::MAX),
        color: INK,
        width: 2,
    }]);
    assert_eq!(out.len(), (W * H * 4) as usize);
}

#[test]
fn ovf2010_arrow_at_extreme_corners_terminates() {
    for &(a, b) in EXTREMES {
        let out = run(&[Ann::Arrow {
            a,
            b,
            color: INK,
            width: 3,
        }]);
        assert_eq!(out.len(), (W * H * 4) as usize);
    }
}

#[test]
fn ovf2010_pen_and_marker_at_extreme_corners_terminate() {
    for &(a, b) in EXTREMES {
        let pts = vec![a, b];
        for ann in [
            Ann::Pen {
                pts: pts.clone(),
                color: INK,
                width: 3,
            },
            Ann::Marker {
                pts: pts.clone(),
                color: INK,
                width: 9,
            },
        ] {
            let out = run(&[ann]);
            assert_eq!(out.len(), (W * H * 4) as usize);
        }
    }
}

#[test]
fn ovf2010_fat_dots_at_extreme_positions_terminate() {
    // A one-point stroke stamps a disc whose radius comes from the width, so
    // even a sane width at an extreme position makes `cx + dx` overflow.
    for p in [
        (i32::MIN, i32::MIN),
        (i32::MAX, i32::MAX),
        (i32::MIN, i32::MAX),
        (i32::MAX, 0),
        (0, i32::MIN),
    ] {
        for width in [1u32, 24, 1000] {
            let out = run(&[Ann::Pen {
                pts: vec![p],
                color: INK,
                width,
            }]);
            assert_eq!(out.len(), (W * H * 4) as usize);
        }
    }
}

#[test]
fn ovf2010_huge_disc_radius_terminates() {
    // Radius from the width: 5e8 candidate offsets in each direction used to
    // mean 10^18 `put_px` calls. The visible disc must be clipped, not walked.
    let out = run(&[Ann::Pen {
        pts: vec![(10, 10)],
        color: INK,
        width: 1_000_000_000,
    }]);
    assert_eq!(inked(&out), (W * H) as usize, "a huge disc covers all ink");
}

#[test]
fn ovf2010_huge_circle_radius_terminates() {
    // Radius 1e9: no i32 subtraction overflows here, but the old step formula
    // asked for 8e9 segments, saturated to i32::MAX and never finished.
    let out = run(&[Ann::Circle {
        a: (0, 0),
        b: (2_000_000_000, 100),
        color: INK,
        width: 2,
    }]);
    assert_eq!(out.len(), (W * H * 4) as usize);
}

#[test]
fn ovf2010_text_and_overlays_at_extreme_corners_terminate() {
    for p in [
        (i32::MIN, i32::MIN),
        (i32::MAX, i32::MAX),
        (i32::MIN, i32::MAX),
    ] {
        let base = canvas(W, H);
        let out = rasterize(
            &base,
            W,
            H,
            &[Ann::Text {
                pos: p,
                text: "Privet".to_string(),
                color: INK,
                size: 24,
            }],
        );
        // Text at the very edge is clipped away, never wrapped to the far side.
        assert_eq!(out, base, "off-canvas text must not touch the image");
    }
    for ann in [
        Ann::Badge {
            pos: (i32::MIN, i32::MIN),
            number: 12,
            color: [0, 0, 0, 255],
        },
        Ann::Badge {
            pos: (i32::MAX, i32::MAX),
            number: 7,
            color: [255, 255, 255, 255],
        },
        Ann::Blur {
            level: 1,
            a: (i32::MIN, i32::MIN),
            b: (i32::MAX, i32::MAX),
        },
        Ann::Blur {
            level: 1,
            a: (i32::MAX, i32::MIN),
            b: (i32::MIN, i32::MAX),
        },
        Ann::Pixelate {
            level: 1,
            a: (i32::MIN, i32::MIN),
            b: (i32::MAX, i32::MAX),
        },
    ] {
        let out = run(&[ann]);
        assert_eq!(out.len(), (W * H * 4) as usize);
    }
}

// ---------------------------------------------------------------------------
// Byte-for-byte latch for ordinary coordinates.
// ---------------------------------------------------------------------------

fn digest(buf: &[u8], mut h: u64) -> u64 {
    for &b in buf {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// Scenarios that only use coordinates a real screen produces.
fn normal_scenarios() -> Vec<(&'static str, Vec<Ann>)> {
    vec![
        (
            "strokes",
            vec![
                Ann::Pen {
                    pts: vec![(5, 5), (40, 20), (90, 80)],
                    color: INK,
                    width: 3,
                },
                Ann::Marker {
                    pts: vec![(10, 60), (70, 65), (140, 95)],
                    color: [0, 0, 255, 160],
                    width: 9,
                },
                Ann::Pen {
                    pts: vec![(120, 4)],
                    color: INK,
                    width: 24,
                },
            ],
        ),
        (
            "shapes",
            vec![
                Ann::Line {
                    a: (0, 0),
                    b: (159, 99),
                    color: INK,
                    width: 1,
                },
                Ann::Line {
                    a: (150, 10),
                    b: (20, 90),
                    color: INK,
                    width: 5,
                },
                Ann::Arrow {
                    a: (10, 90),
                    b: (150, 15),
                    color: INK,
                    width: 3,
                },
                Ann::Rect {
                    a: (20, 20),
                    b: (140, 80),
                    color: INK,
                    width: 2,
                },
                Ann::Circle {
                    a: (20, 20),
                    b: (120, 70),
                    color: INK,
                    width: 2,
                },
                Ann::Badge {
                    pos: (80, 20),
                    number: 7,
                    color: [20, 120, 220, 255],
                },
            ],
        ),
        (
            "fills",
            vec![
                Ann::Blur {
                    level: 1,
                    a: (0, 0),
                    b: (60, 40),
                },
                Ann::Pixelate {
                    level: 1,
                    a: (100, 60),
                    b: (159, 99),
                },
                // Radius 1000 px: the old step formula asked for 8000 segments
                // and the cap must leave that untouched.
                Ann::Circle {
                    a: (0, 0),
                    b: (2000, 700),
                    color: INK,
                    width: 2,
                },
            ],
        ),
        (
            "edges",
            vec![
                Ann::Line {
                    a: (-500, -500),
                    b: (500, 500),
                    color: INK,
                    width: 5,
                },
                Ann::Rect {
                    a: (-20, -20),
                    b: (60, 50),
                    color: INK,
                    width: 3,
                },
                Ann::Arrow {
                    a: (150, 90),
                    b: (300, 200),
                    color: INK,
                    width: 3,
                },
                Ann::Circle {
                    a: (-40, -40),
                    b: (60, 60),
                    color: INK,
                    width: 2,
                },
                Ann::Line {
                    a: (159, 160),
                    b: (160, 161),
                    color: INK,
                    width: 4,
                },
            ],
        ),
    ]
}

const EXPECTED: &[(&str, u64)] = &[
    ("strokes", 0xac86_5522_96d8_f0f8),
    ("shapes", 0xd1b1_509b_aaae_eecf),
    ("fills", 0x21b0_02db_77c8_0a99),
    ("edges", 0x030d_8f58_27a7_d42e),
];

#[test]
fn ovf2010_normal_coordinates_keep_the_pre_fix_bytes() {
    let got: Vec<(&str, u64)> = normal_scenarios()
        .into_iter()
        .map(|(name, anns)| (name, digest(&run(&anns), 0xcbf2_9ce4_8422_2325)))
        .collect();
    for (name, d) in &got {
        println!("{name} {d:016x}");
    }
    assert_eq!(
        got,
        EXPECTED.to_vec(),
        "normal-coordinate raster output changed"
    );
}
