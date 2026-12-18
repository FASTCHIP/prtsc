//! Annotation model + CPU rasterizer for export; egui painter used for live preview.

#[derive(Debug, Clone, PartialEq)]
pub enum Ann {
    Pen {
        pts: Vec<(i32, i32)>,
        color: [u8; 4],
        width: u32,
    },
    Marker {
        pts: Vec<(i32, i32)>,
        color: [u8; 4],
        width: u32,
    },
    Line {
        a: (i32, i32),
        b: (i32, i32),
        color: [u8; 4],
        width: u32,
    },
    Arrow {
        a: (i32, i32),
        b: (i32, i32),
        color: [u8; 4],
        width: u32,
    },
    Rect {
        a: (i32, i32),
        b: (i32, i32),
        color: [u8; 4],
        width: u32,
    },
    Circle {
        a: (i32, i32),
        b: (i32, i32),
        color: [u8; 4],
        width: u32,
    },
    Blur {
        level: usize,
        a: (i32, i32),
        b: (i32, i32),
    },
    /// Mosaic of block means inside the rectangle; the pixels stay in place.
    Pixelate {
        level: usize,
        a: (i32, i32),
        b: (i32, i32),
    },
    /// Numbered disc centred on `pos`; the number is chosen by the caller.
    Badge {
        pos: (i32, i32),
        number: u32,
        color: [u8; 4],
    },
    Text {
        pos: (i32, i32),
        text: String,
        color: [u8; 4],
        size: u32,
    },
}

impl Ann {
    pub fn translate(&mut self, dx: i32, dy: i32) {
        // Saturating on purpose: coordinates come from gesture maths and a
        // drag at the edge of the i32 space must slide the annotation up
        // against the wall instead of panicking in a debug build.
        let shift = |p: &mut (i32, i32)| {
            p.0 = p.0.saturating_add(dx);
            p.1 = p.1.saturating_add(dy);
        };
        match self {
            Self::Pen { pts, .. } | Self::Marker { pts, .. } => pts.iter_mut().for_each(shift),
            Self::Text { pos, .. } | Self::Badge { pos, .. } => shift(pos),
            Self::Line { a, b, .. }
            | Self::Arrow { a, b, .. }
            | Self::Circle { a, b, .. }
            | Self::Rect { a, b, .. }
            | Self::Pixelate { a, b, .. }
            | Self::Blur { a, b, .. } => {
                shift(a);
                shift(b);
            }
        }
    }
}
// ---------------------------------------------------------------------------
// Hit-testing: which annotation does a click land on?
// ---------------------------------------------------------------------------

/// Squared distance from `p` to the segment `a..b`, in square pixels.
fn seg_dist2(a: (i32, i32), b: (i32, i32), p: (i32, i32)) -> f64 {
    let (ax, ay) = (a.0 as f64, a.1 as f64);
    let (bx, by) = (b.0 as f64, b.1 as f64);
    let (px, py) = (p.0 as f64, p.1 as f64);
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0)
    };
    let (cx, cy) = (ax + dx * t, ay + dy * t);
    (px - cx) * (px - cx) + (py - cy) * (py - cy)
}

/// Radius of the disc that keeps an arrow's head selectable, in pixels.
///
/// `draw_arrow` sweeps two barbs `10 + 3 * width` long back from the tip at
/// about ±25°, so their ink ends up 7–22 px away from the shaft — far outside
/// the `width / 2 + slack` band the shaft test uses. The barb length times
/// sin(25°) is how far sideways a click has to be forgiven to still count as
/// landing on the head; 0.42 is sin(25°) rounded up.
fn arrow_head_reach(width: f64) -> f64 {
    0.42 * (10.0 + 3.0 * width)
}

fn point_bounds(pts: &[(i32, i32)]) -> ((i32, i32), (i32, i32)) {
    let mut it = pts.iter();
    match it.next() {
        None => ((0, 0), (0, 0)),
        Some(first) => it.fold((*first, *first), |(lo, hi), q| {
            (
                (lo.0.min(q.0), lo.1.min(q.1)),
                (hi.0.max(q.0), hi.1.max(q.1)),
            )
        }),
    }
}

/// Axis-aligned extent of an annotation, normalised so `min <= max` on both
/// axes even when the gesture was dragged right-to-left or bottom-up.
pub fn bounds(ann: &Ann) -> ((i32, i32), (i32, i32)) {
    let norm =
        |a: (i32, i32), b: (i32, i32)| ((a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1)));
    match ann {
        Ann::Pen { pts, .. } | Ann::Marker { pts, .. } => point_bounds(pts),
        Ann::Line { a, b, .. }
        | Ann::Arrow { a, b, .. }
        | Ann::Rect { a, b, .. }
        | Ann::Circle { a, b, .. }
        | Ann::Pixelate { a, b, .. }
        | Ann::Blur { a, b, .. } => norm(*a, *b),
        Ann::Badge { pos, number, .. } => {
            // Saturated both ways: a badge stamped at the edge of the i32
            // space keeps an ordered box instead of wrapping to the far side.
            let r = badge_radius(*number);
            (
                (pos.0.saturating_sub(r), pos.1.saturating_sub(r)),
                (pos.0.saturating_add(r), pos.1.saturating_add(r)),
            )
        }
        Ann::Text {
            pos, text, size, ..
        } => text_bounds(*pos, text, *size),
    }
}

/// Approximate extent of a text annotation: the exporter places glyphs from
/// `pos` rightwards with a baseline one ascent down, so a click box of one line
/// height and 0.6 em per character covers the ink. 0.6 em is the upper end of
/// the advance widths fontdue reports for this font's Latin and Cyrillic
/// glyphs (0.5–0.62 em), chosen because a half-em box left 23–45 % of the ink
/// of wide glyphs outside the box — `WWW` at size 32 paints 88 px of ink into
/// a 48 px box, so the right half of such a word could not be selected at all.
/// It stays a selection aid estimated per character, not a layout measurement:
/// the real positions come from fontdue at paint time, no wrapping or kerning
/// is modelled here, and a box that is slightly too wide is the safe error.
fn text_bounds(pos: (i32, i32), text: &str, size: u32) -> ((i32, i32), (i32, i32)) {
    let size = clamp_text(size) as i32;
    let em = text.chars().count() as i64;
    let w = (em * size as i64 * 6 / 10)
        .max(size as i64 * 6 / 10)
        .min(i32::MAX as i64) as i32;
    (
        (pos.0, pos.1),
        (pos.0.saturating_add(w), pos.1.saturating_add(size)),
    )
}

/// Does a click at `p` land on this annotation?
///
/// Picking follows the ink: outline tools (rect, circle) answer inside a band
/// around their stroke, so a frame does not swallow everything drawn inside
/// it; area tools (blur, mosaic) answer for their whole box, because that is
/// what they repaint. Thin strokes get `slack` pixels of tolerance so a 1 px
/// pen line stays selectable.
pub fn hit(ann: &Ann, p: (i32, i32), slack: u32) -> bool {
    let tol = slack as f64;
    match ann {
        Ann::Pen { pts, width, .. } | Ann::Marker { pts, width, .. } => {
            // Include the antialiased edge without enlarging the existing drag tolerance.
            let r = (f64::from(*width) * 0.5 + tol)
                .max(f64::from(*width / 2) + 1.0)
                .powi(2);
            let ends = || pts.first().is_some_and(|q| seg_dist2(*q, *q, p) < r);
            pts.windows(2).any(|w| seg_dist2(w[0], w[1], p) < r) || ends()
        }
        Ann::Line { a, b, width, .. } | Ann::Arrow { a, b, width, .. } => {
            let r = f64::from(*width / 2) + 1.0 + tol;
            let shaft = seg_dist2(*a, *b, p) < r * r;
            // An arrow's barbs leave the shaft's band by design, so the shaft
            // test alone makes the head — the thickest, most obvious part of
            // the gesture — unselectable. A disc at the tip covers it.
            let head = matches!(ann, Ann::Arrow { .. }) && {
                let (dx, dy) = (p.0 as f64 - b.0 as f64, p.1 as f64 - b.1 as f64);
                let reach = arrow_head_reach(*width as f64);
                dx * dx + dy * dy <= reach * reach
                    || arrow_tips(*a, *b, *width)
                        .iter()
                        .any(|tip| seg_dist2(*b, *tip, p) < r * r)
            };
            shaft || head
        }
        Ann::Rect { width, .. } => {
            let (lo, hi) = bounds(ann);
            // The stroke is centred on the outline, so half of it lies outside
            // the bounding box. Probe a box widened by the same band, or the
            // outer half of a thick frame stays unpickable: a 7 px rectangle
            // lost 14 % of its ink to the old `inside(bounds)` gate.
            let band = *width as f64 / 2.0 + tol;
            let (px, py) = (p.0 as f64, p.1 as f64);
            let outer = px >= lo.0 as f64 - band
                && px <= hi.0 as f64 + band
                && py >= lo.1 as f64 - band
                && py <= hi.1 as f64 + band;
            let hollow = px > lo.0 as f64 + band
                && px < hi.0 as f64 - band
                && py > lo.1 as f64 + band
                && py < hi.1 as f64 - band;
            outer && !hollow
        }
        Ann::Circle { width, .. } => {
            let (lo, hi) = bounds(ann);
            // Convert before adding: `lo.0 + hi.0` wraps for a circle drawn
            // from i32::MIN to i32::MAX, which turned the centre and the radii
            // into garbage and made the whole gesture unpickable.
            let (cx, cy) = (
                (lo.0 as f64 + hi.0 as f64) / 2.0,
                (lo.1 as f64 + hi.1 as f64) / 2.0,
            );
            let rx = ((hi.0 as f64 - lo.0 as f64) / 2.0).max(0.5);
            let ry = ((hi.1 as f64 - lo.1 as f64) / 2.0).max(0.5);
            // A pixel is pickable if its square intersects the painted ring,
            // including fractional coverage along its inner and outer edges.
            let d = ((f64::from(p.0) - cx).abs(), (f64::from(p.1) - cy).abs());
            let half = f64::from(*width / 2) + 0.5 + tol;
            let inside =
                |x: f64, y: f64, rx: f64, ry: f64| (x / rx).powi(2) + (y / ry).powi(2) <= 1.;
            inside(
                (d.0 - 0.5).max(0.),
                (d.1 - 0.5).max(0.),
                rx + half,
                ry + half,
            ) && (rx <= half || ry <= half || !inside(d.0 + 0.5, d.1 + 0.5, rx - half, ry - half))
        }
        Ann::Blur { .. } | Ann::Pixelate { .. } => {
            let (lo, hi) = bounds(ann);
            inside(lo, hi, p, slack)
        }
        Ann::Badge { pos, number, .. } => {
            let r = badge_radius(*number) as f64 + tol;
            let dx = p.0 as f64 - pos.0 as f64;
            let dy = p.1 as f64 - pos.1 as f64;
            dx * dx + dy * dy <= r * r
        }
        Ann::Text {
            pos, text, size, ..
        } => {
            let (lo, hi) = text_bounds(*pos, text, *size);
            inside(lo, hi, p, slack)
        }
    }
}

fn inside(lo: (i32, i32), hi: (i32, i32), p: (i32, i32), slack: u32) -> bool {
    let s = slack.min(i32::MAX as u32) as i32;
    p.0 >= lo.0.saturating_sub(s)
        && p.1 >= lo.1.saturating_sub(s)
        && p.0 <= hi.0.saturating_add(s)
        && p.1 <= hi.1.saturating_add(s)
}

/// Topmost annotation under the click: the last one wins, because annotations
/// are rasterised in order and the last painted is the one the user sees.
pub fn hit_top(anns: &[Ann], p: (i32, i32), slack: u32) -> Option<usize> {
    anns.iter().rposition(|a| hit(a, p, slack))
}

// ---------------------------------------------------------------------------
// Selectable style levels: pen/marker thickness and text size.
// ---------------------------------------------------------------------------

/// Selectable pen and line widths, in physical pixels, thinnest first.
///
/// The values are odd on purpose: `draw_line` stamps a disc of radius
/// `width / 2` at every step, so a stroke of width `w` covers
/// `2 * (w / 2) + 1` pixels across and an even `6` would paint 7. Odd levels
/// keep the number shown in the toolbar equal to the exported thickness.
pub const STROKE_WIDTHS: [u32; 3] = [1, 3, 7];
/// Selectable highlighter widths, in physical pixels. Always wider than the
/// pen at the same level.
pub const MARKER_WIDTHS: [u32; 3] = [9, 13, 21];
/// Selectable text sizes, in physical pixels.
pub const TEXT_SIZES: [u32; 3] = [14, 20, 32];
/// Smallest text size the rasterizer is asked for.
pub const MIN_TEXT_SIZE: u32 = 6;
/// Largest text size the rasterizer is asked for; keeps a hostile annotation
/// from requesting gigabytes of glyph bitmap.
pub const MAX_TEXT_SIZE: u32 = 256;

fn level_pick(table: &[u32; 3], level: usize) -> u32 {
    table[level.min(table.len() - 1)]
}

/// Pen/line width for a style level; out-of-range levels clamp to the ends.
pub fn stroke_width(level: usize) -> u32 {
    level_pick(&STROKE_WIDTHS, level)
}

/// Marker width for a style level; out-of-range levels clamp to the ends.
pub fn marker_width(level: usize) -> u32 {
    level_pick(&MARKER_WIDTHS, level)
}

/// Text size for a style level; out-of-range levels clamp to the ends.
pub fn text_size(level: usize) -> u32 {
    level_pick(&TEXT_SIZES, level)
}

/// Clamp a free-form text size into the range the rasterizer stays sane in.
pub fn clamp_text(size: u32) -> u32 {
    size.clamp(MIN_TEXT_SIZE, MAX_TEXT_SIZE)
}

pub fn put_px(buf: &mut [u8], w: usize, h: usize, x: i32, y: i32, c: [u8; 4]) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
        return;
    }
    let o = (y as usize * w + x as usize) * 4;
    if c[3] == 255 {
        buf[o..o + 4].copy_from_slice(&c);
    } else {
        let a = c[3] as u32;
        for i in 0..3 {
            buf[o + i] = ((c[i] as u32 * a + buf[o + i] as u32 * (255 - a)) / 255) as u8;
        }
    }
}

fn draw_disc(buf: &mut [u8], w: usize, h: usize, cx: i32, cy: i32, r: i32, c: [u8; 4]) {
    // `cx + dx`, `cy + dy`, `dx * dx` and `r * r` all overflow i32 for a disc
    // placed at the edge of the coordinate space or given a radius wider than
    // the image. The square is evaluated in i64 and the scan is clipped to the
    // pixels that exist, so a disc that fits writes exactly the pixels it
    // always wrote, in the same order, and a huge one costs image-area work
    // instead of 10^18 rejected `put_px` calls.
    if r < 0 || w == 0 || h == 0 {
        return;
    }
    let (cx, cy, r) = (i64::from(cx), i64::from(cy), i64::from(r));
    let (wi, hi) = (w as i64, h as i64);
    let rr = r * r;
    let y_lo = (-r).max(-cy);
    let y_hi = r.min(hi - 1 - cy);
    if y_lo > y_hi {
        return;
    }
    for dy in y_lo..=y_hi {
        // Largest |dx| with dx * dx + dy * dy <= r * r, corrected by integer
        // steps so the outline stays exactly where the float square root
        // rounded it.
        let span = rr - dy * dy;
        let mut lim = (span as f64).sqrt().floor() as i64;
        while lim * lim > span {
            lim -= 1;
        }
        while (lim + 1) * (lim + 1) <= span {
            lim += 1;
        }
        let x_lo = (-lim).max(-cx);
        let x_hi = lim.min(wi - 1 - cx);
        for dx in x_lo..=x_hi {
            put_px(buf, w, h, (cx + dx) as i32, (cy + dy) as i32, c);
        }
    }
}

/// Longest straight walk, in pixels, that one stroke may take before it is
/// clipped to the image instead. A million-pixel segment is far past any real
/// screen, so ordinary strokes keep the exact Bresenham phase they always had,
/// while a segment spanning the i32 space (4.3e9 pixels) is clipped instead of
/// stepping 4e9 times.
const LINE_WALK_BUDGET: i64 = 1 << 20;

/// Clip a segment to an axis-aligned box (Liang-Barsky), in i64/f64.
///
/// Returns the rounded integer endpoints of the visible piece, or `None` when
/// the segment misses the box entirely.
fn clip_segment(
    a: (i64, i64),
    b: (i64, i64),
    left: i64,
    top: i64,
    right: i64,
    bottom: i64,
) -> Option<((i64, i64), (i64, i64))> {
    let (x0, y0) = (a.0 as f64, a.1 as f64);
    let (dx, dy) = ((b.0 - a.0) as f64, (b.1 - a.1) as f64);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [
        (-dx, x0 - left as f64),
        (dx, right as f64 - x0),
        (-dy, y0 - top as f64),
        (dy, bottom as f64 - y0),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
            continue;
        }
        let t = q / p;
        if p < 0.0 {
            if t > t1 {
                return None;
            }
            if t > t0 {
                t0 = t;
            }
        } else {
            if t < t0 {
                return None;
            }
            if t < t1 {
                t1 = t;
            }
        }
    }
    let clamp = |v: f64, lo: i64, hi: i64| (v.round() as i64).clamp(lo, hi);
    Some((
        (
            clamp(x0 + t0 * dx, left, right),
            clamp(y0 + t0 * dy, top, bottom),
        ),
        (
            clamp(x0 + t1 * dx, left, right),
            clamp(y0 + t1 * dy, top, bottom),
        ),
    ))
}

// Integer line primitive: arguments are two physical endpoints and framebuffer layout.
#[allow(clippy::too_many_arguments)]
fn draw_line(
    buf: &mut [u8],
    w: usize,
    h: usize,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    width: u32,
    c: [u8; 4],
) {
    let r = (width as i32 / 2).max(0);
    // i64 spine: `x1 - x0` needs 33 bits for corners at opposite ends of the
    // i32 space, and so does the error term the walk keeps adding to.
    let (mut x, mut y) = (i64::from(x0), i64::from(y0));
    let (mut x1, mut y1) = (i64::from(x1), i64::from(y1));
    let pad = i64::from(r);
    let (right, bottom) = (w as i64 - 1 + pad, h as i64 - 1 + pad);
    // Exact early-out: every stamp of this stroke lands inside the segment's
    // bounding box, and `put_px` drops everything off the framebuffer, so a box
    // that misses the image cannot leave ink. This is what keeps an outline of
    // a 2e9-pixel ellipse cheap.
    if x.max(x1) < -pad || x.min(x1) > right || y.max(y1) < -pad || y.min(y1) > bottom {
        return;
    }
    if (x1 - x).abs().max((y1 - y).abs()) > LINE_WALK_BUDGET {
        // Too long to walk: keep the piece that can reach the image. Ink
        // outside the framebuffer was dropped by `put_px` anyway.
        let piece = clip_segment((x, y), (x1, y1), -pad, -pad, right, bottom);
        let Some((p, q)) = piece else {
            return;
        };
        (x, y) = p;
        (x1, y1) = q;
        if (x1 - x).abs().max((y1 - y).abs()) > LINE_WALK_BUDGET {
            // The padded box is itself enormous: the stroke radius is wider
            // than any image, and every stamp would be clipped away.
            return;
        }
    }
    let dx = (x1 - x).abs();
    let dy = (y1 - y).abs();
    let sx: i64 = if x < x1 { 1 } else { -1 };
    let sy: i64 = if y < y1 { 1 } else { -1 };
    let mut err = dx - dy;
    loop {
        let (px, py) = (x as i32, y as i32);
        if r == 0 {
            put_px(buf, w, h, px, py, c);
        } else {
            draw_disc(buf, w, h, px, py, r, c);
        }
        if x == x1 && y == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 > -dy {
            err -= dy;
            x += sx;
        }
        if e2 < dx {
            err += dx;
            y += sy;
        }
    }
}

fn draw_rect_outline(
    buf: &mut [u8],
    w: usize,
    h: usize,
    a: (i32, i32),
    b: (i32, i32),
    width: u32,
    c: [u8; 4],
) {
    let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
    let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
    draw_line(buf, w, h, x0, y0, x1, y0, width, c);
    draw_line(buf, w, h, x0, y1, x1, y1, width, c);
    draw_line(buf, w, h, x0, y0, x0, y1, width, c);
    draw_line(buf, w, h, x1, y0, x1, y1, width, c);
}

/// Blend the covered fraction once per pixel. Keep zero coverage a true no-op.
fn covered(buf: &mut [u8], w: usize, h: usize, x: i32, y: i32, mut color: [u8; 4], coverage: f64) {
    color[3] = (f64::from(color[3]) * coverage.clamp(0., 1.)).round() as u8;
    if color[3] != 0 {
        put_px(buf, w, h, x, y, color);
    }
}

fn smooth_line(
    buf: &mut [u8],
    w: usize,
    h: usize,
    a: (i32, i32),
    b: (i32, i32),
    width: u32,
    color: [u8; 4],
) {
    scan_capsule(w, h, a, b, width, |x, y, f| {
        covered(buf, w, h, x, y, color, f)
    });
}

/// Scan the narrow band around a capsule, not its full bounding rectangle.
/// Swapping axes on steep slopes keeps the walk bounded by visible pixels.
fn scan_capsule(
    w: usize,
    h: usize,
    a: (i32, i32),
    b: (i32, i32),
    width: u32,
    mut visit: impl FnMut(i32, i32, f64),
) {
    let steep = (i64::from(a.1) - i64::from(b.1)).abs() > (i64::from(a.0) - i64::from(b.0)).abs();
    let swap = |(x, y)| if steep { (y, x) } else { (x, y) };
    let (cols, rows) = if steep { (h, w) } else { (w, h) };
    let (mut a, mut b) = (swap(a), swap(b));
    if a.0 > b.0 {
        std::mem::swap(&mut a, &mut b);
    }
    let dx = f64::from(b.0) - f64::from(a.0);
    let slope = (f64::from(b.1) - f64::from(a.1)) / dx.max(1.);
    // Existing brush sizes are odd and centred on integer pixels.
    let limit = f64::from(width / 2) + 1.;
    let band = limit * (1. + slope * slope).sqrt();
    let start = (f64::from(a.0) - limit).max(0.) as usize;
    let end = ((f64::from(b.0) + limit).ceil() as usize).min(cols);
    for x in start..end {
        let mid = f64::from(a.1) + (x as f64 - f64::from(a.0)).clamp(0., dx) * slope;
        let low = (mid - band).floor().max(0.) as usize;
        let high = ((mid + band).ceil() as usize).min(rows);
        for y in low..high {
            let p = (x as i32, y as i32);
            let coverage = limit - seg_dist2(a, b, p).sqrt();
            let (px, py) = swap(p);
            if coverage > 0. {
                visit(px, py, coverage.min(1.));
            }
        }
    }
}

/// A gesture deposits ink once, even at joins, retraces and crossings.
/// Keep one alpha byte per pixel in the clipped stroke box, not a full RGBA image.
fn freehand(
    buf: &mut [u8],
    w: usize,
    h: usize,
    pts: &[(i32, i32)],
    width: u32,
    mut color: [u8; 4],
) {
    let Some(&first) = pts.first() else {
        return;
    };
    if color[3] == 0 {
        return;
    }
    if pts.len() <= 2 {
        smooth_line(buf, w, h, first, *pts.last().unwrap(), width, color);
        return;
    }
    let ((x0, y0), (x1, y1)) = point_bounds(pts);
    let pad = i64::from(width / 2);
    let clip = |v: i32, d: i64, n: usize| (i64::from(v) + d).clamp(0, n as i64) as usize;
    let left = clip(x0, -pad, w);
    let top = clip(y0, -pad, h);
    let right = clip(x1, pad + 1, w);
    let bottom = clip(y1, pad + 1, h);
    if left >= right || top >= bottom {
        return;
    }
    let stride = right - left;
    let mut mask = vec![0u8; stride * (bottom - top)];
    let alpha = f64::from(color[3]);
    for pair in pts.windows(2) {
        scan_capsule(w, h, pair[0], pair[1], width, |x, y, f| {
            let opacity = (alpha * f).round() as u8;
            if opacity != 0 {
                let index = (y as usize - top) * stride + (x as usize - left);
                mask[index] = mask[index].max(opacity);
            }
        });
    }
    for (dy, row) in mask.chunks_exact(stride).enumerate() {
        for (dx, &a) in row.iter().enumerate() {
            if a != 0 {
                color[3] = a;
                put_px(buf, w, h, (left + dx) as i32, (top + dy) as i32, color);
            }
        }
    }
}

/// Integrate the horizontal extent of the ring across eight subpixel rows.
/// Clip before walking the spans; even extreme coordinates cost at most
/// eight passes over the visible canvas, with no supersampled framebuffer.
fn draw_ellipse_outline(
    buf: &mut [u8],
    w: usize,
    h: usize,
    a: (i32, i32),
    b: (i32, i32),
    width: u32,
    color: [u8; 4],
) {
    let axis = |p: i32, q: i32| {
        (
            (f64::from(p) + f64::from(q)) * 0.5,
            (f64::from(p) - f64::from(q)).abs() * 0.5,
        )
    };
    let (cx, rx) = axis(a.0, b.0);
    let (cy, ry) = axis(a.1, b.1);
    if rx < 1. || ry < 1. || w == 0 || h == 0 {
        return;
    }
    let half = f64::from(width / 2) + 0.5;
    let (ox, oy) = (rx + half, ry + half);
    let (ix, iy) = (rx - half, ry - half);
    const N: usize = 8;
    for y in ((cy - oy).floor() as usize)..((cy + oy + 1.) as usize).min(h) {
        let mut spans = [(0., 0.); N];
        let mut near = ox;
        let mut far = 0_f64;
        for (i, span) in spans.iter_mut().enumerate() {
            let dy = (y as f64 - cy + (i as f64 + 0.5) / N as f64 - 0.5).abs();
            if dy >= oy {
                continue;
            }
            let extent = |r: f64, s: f64| r * (1. - (dy / s) * (dy / s)).max(0.).sqrt();
            let outer = extent(ox, oy);
            let inner = if ix > 0. && dy < iy {
                extent(ix, iy)
            } else {
                0.
            };
            *span = (inner, outer);
            near = near.min(inner);
            far = far.max(outer);
        }
        if far == 0. {
            continue;
        }
        // Each pixel is visited once, including where the two sides meet.
        let split = (cx.ceil() as usize).min(w);
        let left =
            ((cx - far - 0.5).ceil() as usize)..((cx - near + 0.5).ceil() as usize).min(split);
        let right = ((cx + near - 0.5).ceil() as usize).max(split)
            ..((cx + far + 0.5).ceil() as usize).min(w);
        for x in left.chain(right) {
            let d = (x as f64 - cx).abs();
            let overlap = |radius: f64| ((d + 0.5).min(radius) - (d - 0.5).max(-radius)).max(0.);
            let sum: f64 = spans
                .iter()
                .map(|&(inner, outer)| overlap(outer) - overlap(inner))
                .sum();
            covered(buf, w, h, x as i32, y as i32, color, sum / N as f64);
        }
    }
}
fn draw_arrow(
    buf: &mut [u8],
    w: usize,
    h: usize,
    a: (i32, i32),
    b: (i32, i32),
    width: u32,
    c: [u8; 4],
) {
    smooth_line(buf, w, h, a, b, width, c);
    for tip in arrow_tips(a, b, width) {
        smooth_line(buf, w, h, b, tip, width, c);
    }
}

fn arrow_tips(a: (i32, i32), b: (i32, i32), width: u32) -> [(i32, i32); 2] {
    // head: two lines back from b at ±31 degrees
    // i64 difference: `b.0 - a.0` overflows i32 for corners at opposite ends of
    // the space, and the head only needs the direction anyway.
    let dx = (i64::from(b.0) - i64::from(a.0)) as f64;
    let dy = (i64::from(b.1) - i64::from(a.1)) as f64;
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let ux = dx / len;
    let uy = dy / len;
    let hl = (10.0 + 3.0 * width as f64) as i32;
    [2.6f64, -2.6f64].map(|ang| {
        let cos = ang.cos();
        let sin = ang.sin();
        let hx = (ux * cos - uy * sin) * hl as f64;
        let hy = (ux * sin + uy * cos) * hl as f64;
        (
            (f64::from(b.0) + hx).round() as i32,
            (f64::from(b.1) + hy).round() as i32,
        )
    })
}

/// System font for text annotations (best effort).
pub fn font_path() -> Option<String> {
    #[cfg(windows)]
    let candidates = vec!["C:\\Windows\\Fonts\\segoeui.ttf".to_string()];
    #[cfg(not(windows))]
    let candidates = vec![
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf".to_string(),
        "/usr/share/fonts/google-noto/NotoSans-Regular.ttf".to_string(),
        "/usr/share/fonts/dejavu/DejaVuSans.ttf".to_string(),
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".to_string(),
        "/usr/share/fonts/TTF/DejaVuSans.ttf".to_string(),
    ];
    candidates
        .into_iter()
        .find(|p| std::path::Path::new(p).exists())
}

fn draw_text(
    buf: &mut [u8],
    w: usize,
    h: usize,
    pos: (i32, i32),
    text: &str,
    size: u32,
    c: [u8; 4],
) {
    if text.is_empty() {
        return;
    }
    let size = clamp_text(size);
    static FONT: std::sync::OnceLock<Option<fontdue::Font>> = std::sync::OnceLock::new();
    let Some(font) = FONT.get_or_init(|| {
        fontdue::Font::from_bytes(
            std::fs::read(font_path()?).ok()?,
            fontdue::FontSettings::default(),
        )
        .ok()
    }) else {
        return;
    };
    // Keep fractional advances until glyph placement, not one truncation per letter.
    let mut x = f64::from(pos.0);
    let mut previous = None;
    // The click point is the top of the text's line box, the same convention
    // the live preview uses (`Align2::LEFT_TOP`). A baseline sits one ascent
    // below that top, so the cap height of "H" only matters as a fallback when
    // the font reports no vertical metrics.
    let cap_h = font.rasterize('H', size as f32).0.height as i32;
    let ascent = font
        .horizontal_line_metrics(size as f32)
        .map_or(cap_h, |m| m.ascent.round() as i32);
    // Saturating arithmetic: annotation positions are i32 and a caller bug (or a
    // future importer) can hand in extremes; a wrap would flip the glyph to the
    // opposite side of the image instead of simply landing out of bounds.
    let baseline = pos.1.saturating_add(ascent);
    for ch in text.chars() {
        if let Some(left) = previous {
            x += f64::from(font.horizontal_kern(left, ch, size as f32).unwrap_or(0.));
        }
        previous = Some(ch);
        let pen = x.round() as i32;
        let (metrics, bitmap) = font.rasterize(ch, size as f32);
        let gw = metrics.width;
        let gh = metrics.height;
        for yy in 0..gh {
            for xx in 0..gw {
                let alpha = bitmap[yy * gw + xx];
                if alpha == 0 {
                    continue;
                }
                // bitmap row 0 = top; y-up offsets from baseline
                let px = pen.saturating_add(metrics.xmin).saturating_add(xx as i32);
                let py = baseline
                    .saturating_sub(metrics.ymin)
                    .saturating_sub(gh as i32 - 1)
                    .saturating_add(yy as i32);
                let mut cc = c;
                cc[3] = (c[3] as u16 * alpha as u16 / 255) as u8;
                put_px(buf, w, h, px, py, cc);
            }
        }
        x += f64::from(metrics.advance_width);
    }
}

/// Rasterize annotations over a copy of `base` (RGBA8, w*h).
///
/// A `base` whose length is not exactly `w * h * 4` is returned unchanged
/// instead of being indexed: every drawing primitive bounds-checks `x`/`y`
/// against `w`/`h` only, so a short buffer would panic mid-stroke.
pub fn rasterize(base: &[u8], w: u32, h: u32, anns: &[Ann]) -> Vec<u8> {
    rasterize_owned(base.to_vec(), w, h, anns)
}

/// Paint directly onto an owned crop; the capture itself remains immutable.
pub fn rasterize_owned(mut buf: Vec<u8>, w: u32, h: u32, anns: &[Ann]) -> Vec<u8> {
    let expected = u64::from(w)
        .checked_mul(u64::from(h))
        .and_then(|n| n.checked_mul(4));
    if expected != Some(buf.len() as u64) {
        return buf;
    }
    for a in anns {
        match a {
            Ann::Pen { pts, color, width } | Ann::Marker { pts, color, width } => {
                let mut ink = *color;
                if matches!(a, Ann::Marker { .. }) {
                    ink[3] = ink[3].min(110);
                }
                freehand(&mut buf, w as usize, h as usize, pts, *width, ink);
            }
            Ann::Blur { a, b, level } => {
                let x = a.0.min(b.0).max(0) as u32;
                let y = a.1.min(b.1).max(0) as u32;
                let right = (a.0.max(b.0).max(0) as u32).min(w);
                let bottom = (a.1.max(b.1).max(0) as u32).min(h);
                if x < right && y < bottom {
                    blur_rect(
                        &mut buf,
                        w as usize,
                        h as usize,
                        (x, y, right - x, bottom - y),
                        effect_size(false, *level),
                    );
                }
            }
            Ann::Pixelate { a, b, level } => {
                pixelate_rgba(&mut buf, w, h, *a, *b, effect_size(true, *level))
            }
            Ann::Badge { pos, number, color } => draw_badge(&mut buf, w, h, *pos, *number, *color),
            Ann::Line { a, b, color, width } => {
                smooth_line(&mut buf, w as usize, h as usize, *a, *b, *width, *color)
            }
            Ann::Arrow { a, b, color, width } => {
                draw_arrow(&mut buf, w as usize, h as usize, *a, *b, *width, *color)
            }
            Ann::Rect { a, b, color, width } => {
                draw_rect_outline(&mut buf, w as usize, h as usize, *a, *b, *width, *color)
            }
            Ann::Circle { a, b, color, width } => {
                draw_ellipse_outline(&mut buf, w as usize, h as usize, *a, *b, *width, *color)
            }
            Ann::Text {
                pos,
                text,
                color,
                size,
            } => draw_text(&mut buf, w as usize, h as usize, *pos, text, *size, *color),
        }
    }
    buf
}

/// Two-pass box blur inside rect (x,y,w,h) of base; mutates buf.
pub fn blur_rect(buf: &mut [u8], w: usize, h: usize, rect: (u32, u32, u32, u32), radius: u32) {
    let (rx, ry, rw, rh) = rect;
    let x0 = rx as usize;
    let y0 = ry as usize;
    let x1 = rx.saturating_add(rw).min(w as u32) as usize;
    let y1 = ry.saturating_add(rh).min(h as u32) as usize;
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let mut tmp = vec![0u8; (x1 - x0) * (y1 - y0) * 4];
    let r = radius as usize;
    for _ in 0..2 {
        // horizontal: buf -> tmp
        for y in y0..y1 {
            for x in x0..x1 {
                let sx = x.saturating_sub(r).max(x0);
                let ex = (x + r).min(x1 - 1);
                let mut acc = [0u32; 4];
                for xx in sx..=ex {
                    for c in 0..4 {
                        acc[c] += buf[(y * w + xx) * 4 + c] as u32;
                    }
                }
                let n = (ex - sx + 1) as u32;
                for c in 0..4 {
                    tmp[((y - y0) * (x1 - x0) + (x - x0)) * 4 + c] = (acc[c] / n) as u8;
                }
            }
        }
        // vertical: tmp -> buf
        for y in y0..y1 {
            for x in x0..x1 {
                let sy = y.saturating_sub(r).max(y0);
                let ey = (y + r).min(y1 - 1);
                let mut acc = [0u32; 4];
                for yy in sy..=ey {
                    for c in 0..4 {
                        acc[c] += tmp[((yy - y0) * (x1 - x0) + (x - x0)) * 4 + c] as u32;
                    }
                }
                let n = (ey - sy + 1) as u32;
                for c in 0..4 {
                    buf[(y * w + x) * 4 + c] = (acc[c] / n) as u8;
                }
            }
        }
    }
}

/// Side of one mosaic block, in physical pixels.
pub const PIXELATE_BLOCK: u32 = 8;
pub fn effect_size(pixelate: bool, level: usize) -> u32 {
    let levels = if pixelate {
        [4, PIXELATE_BLOCK, 16]
    } else {
        [3, 6, 12]
    };
    levels[level.min(2)]
}

/// Replace each block's RGB with the block mean inside the rectangle `a`..`b`.
///
/// Either corner order is accepted, the rectangle is clipped to the image and
/// the right/bottom edges are exclusive. The grid is anchored at the clipped
/// top-left corner, so clipping never shifts the blocks against the visible
/// rectangle. Every pixel keeps its own alpha byte, no pixel outside the
/// rectangle is written and no allocation is made: per block state is three
/// `u64` sums and a count, so `u32::MAX` dimensions and `i32::MIN`/`i32::MAX`
/// corners cannot overflow or panic. `block < 2`, an empty rectangle and a
/// buffer whose length is not `w * h * 4` are no-ops.
pub fn pixelate_rgba(buf: &mut [u8], w: u32, h: u32, a: (i32, i32), b: (i32, i32), block: u32) {
    if block < 2 || w == 0 || h == 0 {
        return;
    }
    // `w * h * 4` is not representable for the largest `u32` pairs, so the
    // length check must not multiply blindly: an overflow would panic in debug
    // builds and wrap in release ones.
    if u64::from(w)
        .checked_mul(u64::from(h))
        .and_then(|n| n.checked_mul(4))
        != Some(buf.len() as u64)
    {
        return;
    }
    let width = i64::from(w);
    let height = i64::from(h);
    let left = i64::from(a.0.min(b.0)).clamp(0, width);
    let right = i64::from(a.0.max(b.0)).clamp(0, width);
    let top = i64::from(a.1.min(b.1)).clamp(0, height);
    let bottom = i64::from(a.1.max(b.1)).clamp(0, height);
    if left >= right || top >= bottom {
        return;
    }
    let side = i64::from(block);
    let stride = w as usize;
    let mut by = top;
    while by < bottom {
        let block_bottom = (by + side).min(bottom);
        let mut bx = left;
        while bx < right {
            let block_right = (bx + side).min(right);
            let mut sum = [0u64; 3];
            let mut count = 0u64;
            for y in by..block_bottom {
                let row = y as usize * stride;
                for x in bx..block_right {
                    let o = (row + x as usize) * 4;
                    sum[0] += u64::from(buf[o]);
                    sum[1] += u64::from(buf[o + 1]);
                    sum[2] += u64::from(buf[o + 2]);
                    count += 1;
                }
            }
            let mean = [
                (sum[0] / count) as u8,
                (sum[1] / count) as u8,
                (sum[2] / count) as u8,
            ];
            for y in by..block_bottom {
                let row = y as usize * stride;
                for x in bx..block_right {
                    let o = (row + x as usize) * 4;
                    buf[o..o + 3].copy_from_slice(&mean);
                }
            }
            bx = block_right;
        }
        by = block_bottom;
    }
}

// ---------------------------------------------------------------------------
// Numbered badges: a 5x7 built-in glyph set, so no font file is needed.
// ---------------------------------------------------------------------------

const BADGE_GLYPHS: [[u8; 7]; 10] = [
    [
        0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
    ],
    [
        0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
    ],
    [
        0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111,
    ],
    [
        0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110,
    ],
    [
        0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
    ],
    [
        0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
    ],
    [
        0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
    ],
    [
        0b11111, 0b00001, 0b00010, 0b00100, 0b00100, 0b00100, 0b00100,
    ],
    [
        0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
    ],
    [
        0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
    ],
];
const GLYPH_W: i64 = 5;
const GLYPH_H: i64 = 7;
/// Digit advance: glyph width plus a one-unit gap.
const ADVANCE: i64 = 6;
const GLYPH_SCALE: i64 = 2;
const RING: i64 = 2;
const PAD: i64 = 2;
const BADGE_BLACK: [u8; 4] = [0, 0, 0, 255];
const BADGE_WHITE: [u8; 4] = [255, 255, 255, 255];

fn badge_digits(number: u32) -> i64 {
    let mut n = number;
    let mut d = 1;
    while n >= 10 {
        n /= 10;
        d += 1;
    }
    d
}

/// Smallest radius (physical pixels) that shows `number` without cropping it.
pub fn badge_radius(number: u32) -> i32 {
    let n = badge_digits(number);
    let half_w = (GLYPH_W + ADVANCE * (n - 1)) * GLYPH_SCALE / 2;
    let half_h = GLYPH_H * GLYPH_SCALE / 2;
    let target = half_w * half_w + half_h * half_h;
    let mut inner = 0;
    while inner * inner < target {
        inner += 1;
    }
    (inner + RING + PAD) as i32
}

fn badge_luminance(c: [u8; 4]) -> f64 {
    let linear = |channel: u8| {
        let v = f64::from(channel) / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(c[0]) + 0.7152 * linear(c[1]) + 0.0722 * linear(c[2])
}

/// Ink readable on the disc as it will actually appear on `bg`.
///
/// The disc may be translucent, so the fill is composited over the background
/// first: a white badge at 10% over a dark screenshot needs white digits, not
/// black ones. The choice is made on the composited colour, never on the raw
/// fill, which is why the ink stays readable at any alpha. The live preview
/// uses the same function, so what you see while drawing is what gets drawn.
pub fn badge_ink(fill: [u8; 4], bg: [u8; 4]) -> [u8; 4] {
    let sa = u32::from(fill[3]);
    let ia = 255 - sa;
    let mut over = [0u8; 4];
    for i in 0..3 {
        over[i] = ((u32::from(fill[i]) * sa + u32::from(bg[i]) * ia) / 255) as u8;
    }
    let level = badge_luminance(over) + 0.05;
    if level / 0.05 >= 1.05 / level {
        BADGE_BLACK
    } else {
        BADGE_WHITE
    }
}

fn badge_px(buf: &mut [u8], w: i64, h: i64, x: i64, y: i64, c: [u8; 4]) {
    if x < 0 || y < 0 || x >= w || y >= h {
        return;
    }
    let offset = (y as i128) * (w as i128) + x as i128;
    let offset = offset * 4;
    if offset + 4 > buf.len() as i128 {
        return;
    }
    let o = offset as usize;
    if c[3] == 255 {
        buf[o..o + 4].copy_from_slice(&c);
        return;
    }
    if c[3] == 0 {
        return;
    }
    let sa = u32::from(c[3]);
    let da = u32::from(buf[o + 3]);
    let ia = 255 - sa;
    let out_a = sa + (da * ia + 127) / 255;
    if out_a == 0 {
        return;
    }
    for i in 0..3 {
        let num = u32::from(c[i]) * sa + u32::from(buf[o + i]) * da * ia / 255;
        buf[o + i] = ((num + out_a / 2) / out_a).min(255) as u8;
    }
    buf[o + 3] = out_a as u8;
}

fn badge_disc(buf: &mut [u8], w: i64, h: i64, cx: i64, cy: i64, r: i64, c: [u8; 4]) {
    if r < 0 {
        return;
    }
    let r2 = r * r;
    let mut dy = -r;
    while dy <= r {
        let y = cy + dy;
        if y >= 0 && y < h {
            let mut dx = -r;
            while dx <= r {
                if dx * dx + dy * dy <= r2 {
                    badge_px(buf, w, h, cx + dx, y, c);
                }
                dx += 1;
            }
        }
        dy += 1;
    }
}

#[allow(clippy::too_many_arguments)]
fn badge_ring(
    buf: &mut [u8],
    w: i64,
    h: i64,
    cx: i64,
    cy: i64,
    r_outer: i64,
    r_inner: i64,
    c: [u8; 4],
) {
    if r_outer <= 0 || r_outer <= r_inner {
        return;
    }
    let ro2 = r_outer * r_outer;
    let ri2 = r_inner * r_inner;
    let mut dy = -r_outer;
    while dy <= r_outer {
        let y = cy + dy;
        if y >= 0 && y < h {
            let mut dx = -r_outer;
            while dx <= r_outer {
                let d2 = dx * dx + dy * dy;
                if d2 <= ro2 && d2 > ri2 {
                    badge_px(buf, w, h, cx + dx, y, c);
                }
                dx += 1;
            }
        }
        dy += 1;
    }
}

fn badge_glyph(buf: &mut [u8], w: i64, h: i64, x0: i64, y0: i64, digit: u8, c: [u8; 4]) {
    let glyph = &BADGE_GLYPHS[(digit % 10) as usize];
    for (gy, row) in glyph.iter().enumerate() {
        if *row == 0 {
            continue;
        }
        for gx in 0..GLYPH_W {
            if row & (1u8 << (GLYPH_W as u32 - 1 - gx as u32)) == 0 {
                continue;
            }
            for sy in 0..GLYPH_SCALE {
                for sx in 0..GLYPH_SCALE {
                    badge_px(
                        buf,
                        w,
                        h,
                        x0 + gx * GLYPH_SCALE + sx,
                        y0 + gy as i64 * GLYPH_SCALE + sy,
                        c,
                    );
                }
            }
        }
    }
}

/// Draw the badge centred on `center` into an RGBA8 buffer of `w` x `h`.
///
/// `color` fills the disc; the digits and the thin ring are white on dark
/// discs and black on light ones, decided from the fill composited over the
/// background pixel under `center`. Digits are never cropped: the radius grows
/// with the digit count, so values above 999 stay fully readable. A fully
/// transparent fill draws nothing, and every write is clipped to the buffer,
/// so off-screen centres and short buffers are safe.
pub fn draw_badge(buf: &mut [u8], w: u32, h: u32, center: (i32, i32), number: u32, color: [u8; 4]) {
    if w == 0 || h == 0 || color[3] == 0 {
        return;
    }
    if (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(4))
        != Some(buf.len())
    {
        return;
    }
    let wi = i64::from(w);
    let hi = i64::from(h);
    let r = i64::from(badge_radius(number));
    let cx = i64::from(center.0);
    let cy = i64::from(center.1);
    if cx + r < 0 || cy + r < 0 || cx - r >= wi || cy - r >= hi {
        return;
    }
    // Ink is chosen from the disc as it will look over the real background.
    let (sx, sy) = (cx.clamp(0, wi - 1), cy.clamp(0, hi - 1));
    let o = (sy as usize * w as usize + sx as usize) * 4;
    let bg = [buf[o], buf[o + 1], buf[o + 2], buf[o + 3]];
    let ink = badge_ink(color, bg);
    let inner = (r - RING).max(0);
    badge_disc(buf, wi, hi, cx, cy, inner, color);
    badge_ring(buf, wi, hi, cx, cy, r, inner, ink);

    let n = badge_digits(number);
    let block_w = (GLYPH_W + ADVANCE * (n - 1)) * GLYPH_SCALE;
    let block_h = GLYPH_H * GLYPH_SCALE;
    let x0 = cx - block_w / 2;
    let y0 = cy - block_h / 2;
    let mut digits = [0u8; 10];
    let mut rest = number;
    let mut i = n as usize;
    while i > 0 {
        i -= 1;
        digits[i] = (rest % 10) as u8;
        rest /= 10;
    }
    for (i, digit) in digits.iter().enumerate().take(n as usize) {
        badge_glyph(
            buf,
            wi,
            hi,
            x0 + i as i64 * ADVANCE * GLYPH_SCALE,
            y0,
            *digit,
            ink,
        );
    }
}

#[cfg(test)]
#[path = "editor_ovf2010_tests.rs"]
mod ovf2010_tests;

#[cfg(test)]
#[path = "ovf_counterexamples.rs"]
mod ovf_counterexamples;

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas(w: u32, h: u32, bg: [u8; 4]) -> Vec<u8> {
        let mut v = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..w * h {
            v.extend_from_slice(&bg);
        }
        v
    }

    fn px(buf: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
        let o = ((y * w + x) * 4) as usize;
        [buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]
    }

    #[test]
    fn pixelate_block_means_alpha_and_outside() {
        let mut buf = canvas(4, 4, [10, 20, 30, 200]);
        // Distinct RGB per pixel inside a 4x4 area; alpha stays as it was.
        for y in 0..4u32 {
            for x in 0..4u32 {
                let o = ((y * 4 + x) * 4) as usize;
                buf[o] = (x * 16) as u8;
                buf[o + 1] = (y * 16) as u8;
                buf[o + 2] = 128;
                buf[o + 3] = 40 + (x + y) as u8;
            }
        }
        let mut out = buf.clone();
        pixelate_rgba(&mut out, 4, 4, (0, 0), (4, 4), 2);
        // Block (0,0) covers x=0,1 y=0,1: r mean (0+16)/2=8, g (0+16)/2=8, b 128.
        assert_eq!(px(&out, 4, 0, 0), [8, 8, 128, 40]);
        assert_eq!(px(&out, 4, 1, 1), [8, 8, 128, 42]);
        // Alpha bytes are preserved per pixel, not averaged away.
        assert_eq!(out[3], buf[3]);
        assert_eq!(out[19], buf[19]);
    }

    #[test]
    fn pixelate_reversed_edges_clipped_and_outside_untouched() {
        let mut buf = canvas(6, 5, [200, 100, 50, 255]);
        for y in 0..5u32 {
            for x in 0..6u32 {
                let o = ((y * 6 + x) * 4) as usize;
                buf[o] = (x * 40) as u8;
                buf[o + 1] = (y * 50) as u8;
            }
        }
        let before = buf.clone();
        // Reversed corners, right/bottom edges outside the image: clipped to 6x5.
        let mut out = buf.clone();
        pixelate_rgba(&mut out, 6, 5, (40, 30), (-5, -5), 2);
        assert_ne!(out, before);
        // A rectangle that ends at x=2 leaves column 2 and beyond untouched.
        let mut part = before.clone();
        pixelate_rgba(&mut part, 6, 5, (2, 0), (0, 2), 2);
        for y in 0..5u32 {
            for x in 2..6u32 {
                assert_eq!(px(&part, 6, x, y), px(&before, 6, x, y), "{x},{y}");
            }
        }
    }

    #[test]
    fn pixelate_noops() {
        let buf = canvas(3, 3, [1, 2, 3, 4]);
        for (block, a, b) in [
            (0u32, (0, 0), (3, 3)),
            (1, (0, 0), (3, 3)),
            (4, (1, 1), (1, 1)),
            (u32::MAX, (i32::MIN, i32::MIN), (i32::MAX, i32::MAX)),
        ] {
            let mut out = buf.clone();
            pixelate_rgba(&mut out, 3, 3, a, b, block);
            if block == u32::MAX {
                // Full-frame pixelation must not panic and must stay in bounds.
                assert_eq!(out.len(), buf.len());
            } else {
                assert_eq!(out, buf);
            }
        }
        let mut short = buf.clone();
        short.pop();
        let mut out = short.clone();
        pixelate_rgba(&mut out, 3, 3, (0, 0), (3, 3), 2);
        assert_eq!(out, short);
        // u32::MAX squared times four is not representable in u64: the length
        // check must not overflow, in either profile.
        let mut tiny = [0u8; 8];
        let before = tiny;
        pixelate_rgba(&mut tiny, u32::MAX, u32::MAX, (0, 0), (10, 10), 2);
        assert_eq!(tiny, before);
    }

    #[test]
    fn badge_ink_ignores_the_background_for_opaque_fills() {
        let presets = [
            [255, 255, 255, 255],
            [255, 64, 64, 255],
            [255, 160, 32, 255],
            [255, 230, 0, 255],
            [64, 200, 90, 255],
            [64, 140, 255, 255],
            [170, 90, 220, 255],
            [20, 20, 20, 255],
        ];
        for fill in presets {
            // The live preview passes no background; for an opaque fill that has
            // to give exactly the ink the export picks over any real background.
            let preview = badge_ink(fill, [0, 0, 0, 0]);
            assert_eq!(preview, badge_ink(fill, [250, 250, 250, 255]), "{fill:?}");
            assert_eq!(preview, badge_ink(fill, [10, 10, 10, 255]), "{fill:?}");
        }
        assert_eq!(badge_ink([255, 255, 255, 26], [5, 5, 5, 255]), BADGE_WHITE);
        assert_eq!(badge_ink([255, 255, 255, 255], [5, 5, 5, 255]), BADGE_BLACK);
    }

    #[test]
    fn badge_radius_grows_with_digits() {
        assert!(badge_radius(9) < badge_radius(10));
        assert!(badge_radius(99) < badge_radius(100));
        assert!(badge_radius(999) < badge_radius(1000));
        assert_eq!(badge_radius(1), badge_radius(9));
    }

    #[test]
    fn badge_digits_stay_inside_the_disc() {
        for number in [1u32, 9, 10, 42, 999, 1000, 12345, 999_999_999] {
            let w = 120;
            let h = 120;
            let bg = [90, 90, 90, 255];
            let mut buf = canvas(w, h, bg);
            draw_badge(&mut buf, w, h, (60, 60), number, [255, 64, 64, 255]);
            let r = badge_radius(number);
            let mut painted = 0;
            for y in 0..h {
                for x in 0..w {
                    if px(&buf, w, x, y) != bg {
                        assert!(
                            (x as i32 - 60).abs() <= r && (y as i32 - 60).abs() <= r,
                            "number {number} painted outside r at {x},{y}"
                        );
                        painted += 1;
                    }
                }
            }
            assert!(painted > 0, "number {number} drew nothing");
        }
    }

    #[test]
    fn badge_translucent_fill_keeps_contrast_over_dark_background() {
        let (w, h) = (64u32, 64u32);
        let bg = [5, 5, 5, 255];
        let mut buf = canvas(w, h, bg);
        draw_badge(&mut buf, w, h, (32, 32), 1, [255, 255, 255, 26]);
        // The disc composites to a dark grey, so the digits must be white; black
        // digits over it would be about 1.2:1. Count both kinds of pixel.
        let mut whites = 0;
        let mut blacks = 0;
        for y in 0..h {
            for x in 0..w {
                let p = px(&buf, w, x, y);
                if p[0] > 200 && p[1] > 200 && p[2] > 200 {
                    whites += 1;
                }
                if p[0] == 0 && p[1] == 0 && p[2] == 0 {
                    blacks += 1;
                }
            }
        }
        assert!(whites > 8, "no white digits on a translucent badge");
        assert_eq!(blacks, 0, "black ink was chosen over a dark disc");
    }

    #[test]
    fn badge_transparent_fill_paints_nothing() {
        let bg = [12, 34, 56, 255];
        let mut buf = canvas(40, 40, bg);
        let before = buf.clone();
        draw_badge(&mut buf, 40, 40, (20, 20), 3, [255, 255, 255, 0]);
        assert_eq!(buf, before);
    }

    #[test]
    fn badge_offscreen_and_short_buffer_are_safe() {
        let mut buf = canvas(16, 16, [0, 0, 0, 255]);
        draw_badge(&mut buf, 16, 16, (-1000, -1000), 7, [255, 255, 255, 255]);
        draw_badge(&mut buf, 16, 16, (i32::MAX, i32::MIN), 7, [0, 0, 0, 255]);
        assert_eq!(buf.len(), 16 * 16 * 4);
        let mut short = [7u8; 10];
        draw_badge(&mut short, 16, 16, (0, 0), 1, [255, 255, 255, 255]);
        assert_eq!(short, [7u8; 10]);
    }

    #[test]
    fn rasterize_applies_pixelate_and_badge_in_order() {
        let (w, h) = (32u32, 32u32);
        let base = canvas(w, h, [0, 0, 0, 255]);
        let anns = vec![
            Ann::Pixelate {
                level: 1,
                a: (0, 0),
                b: (16, 16),
            },
            Ann::Badge {
                pos: (24, 24),
                number: 2,
                color: [255, 255, 255, 255],
            },
        ];
        let out = rasterize(&base, w, h, &anns);
        assert_eq!(out.len(), base.len());
        // A flat black area stays flat when pixelated: the mosaic is idempotent.
        assert_eq!(px(&out, w, 4, 4), [0, 0, 0, 255]);
        // The badge paints its disc: some pixels near the centre change.
        let mut painted = 0;
        for y in 14..32u32 {
            for x in 16..32u32 {
                if px(&out, w, x, y) != [0, 0, 0, 255] {
                    painted += 1;
                }
            }
        }
        assert!(painted > 20, "badge left no visible pixels: {painted}");
        // A badge translates with the selection, a pixelation rectangle too.
        let mut moved = anns.clone();
        for a in &mut moved {
            a.translate(4, 0);
        }
        let moved_out = rasterize(&base, w, h, &moved);
        assert_ne!(out, moved_out);
    }

    #[test]
    fn antialiasing_is_reversible_and_all_visible_ink_is_pickable() {
        let color = [0, 0, 0, 255];
        let base = vec![255; 96 * 96 * 4];
        for width in STROKE_WIDTHS {
            for (a, b) in [
                ((8, 13), (85, 56)),
                ((72, 87), (38, 6)),
                ((-12, 9), (64, 78)),
            ] {
                let line = |a, b| Ann::Line { a, b, width, color };
                let ellipse = |a, b| Ann::Circle { a, b, width, color };
                for shape in [line(a, b), ellipse(a, b), Ann::Arrow { a, b, width, color }] {
                    let pixels = rasterize(&base, 96, 96, std::slice::from_ref(&shape));
                    let mut partial = 0;
                    for (i, p) in pixels.as_chunks::<4>().0.iter().enumerate() {
                        if p[0] == 255 {
                            continue;
                        }
                        if p[0] != 0 {
                            partial += 1;
                        }
                        assert_eq!(p[3], 255);
                        assert!(
                            hit(&shape, ((i % 96) as i32, (i / 96) as i32), 0),
                            "{shape:?} at {i}"
                        );
                    }
                    assert!(partial > 15, "missing smooth edge: {shape:?}");
                    let reverse = match shape {
                        Ann::Line { .. } => line(b, a),
                        Ann::Circle { .. } => ellipse(b, a),
                        _ => continue,
                    };
                    assert!(pixels == rasterize(&base, 96, 96, &[reverse]));
                }
            }
        }
    }

    #[test]
    fn ellipse_preserves_half_pixel_symmetry_and_clear_centre() {
        let im = rasterize(
            &vec![255; 100 * 80 * 4],
            100,
            80,
            &[Ann::Circle {
                a: (6, 13),
                b: (93, 66),
                width: 3,
                color: [0, 0, 0, 255],
            }],
        );
        let sample = |x: usize, y: usize| im[(y * 100 + x) * 4];
        for y in 0..80 {
            for x in 0..100 {
                assert_eq!(sample(x, y), sample(99 - x, y));
                assert_eq!(sample(x, y), sample(x, 79 - y));
            }
        }
        assert_eq!(sample(50, 40), 255);
        assert_eq!(sample(50, 13), 0);
    }

    #[test]
    fn fractional_advances_do_not_accumulate_truncation() {
        let Some(path) = font_path() else { return };
        let font = fontdue::Font::from_bytes(
            std::fs::read(path).unwrap(),
            fontdue::FontSettings::default(),
        )
        .unwrap();
        let size = 25;
        let draw = |text: &str| {
            let buf = rasterize(
                &vec![255; 1000 * 60 * 4],
                1000,
                60,
                &[Ann::Text {
                    pos: (4, 1),
                    text: text.into(),
                    color: [0, 0, 0, 255],
                    size,
                }],
            );
            buf.as_chunks::<4>()
                .0
                .iter()
                .enumerate()
                .filter(|(_, p)| p[0] != 255)
                .map(|(i, _)| i % 1000)
                .max()
                .unwrap()
        };
        let step = f64::from(font.metrics('ш', size as f32).advance_width)
            + f64::from(
                font.horizontal_kern('ш', 'ш', size as f32)
                    .unwrap_or_default(),
            );
        assert_eq!(
            draw(&"ш".repeat(25)) - draw("ш"),
            (24. * step).round() as usize
        );
    }

    #[cfg(test)]
    mod freehand_tests {
        use super::*;
        #[test]
        fn retraces_and_subdivision_do_not_change_a_single_stroke() {
            let base = vec![255; 96 * 64 * 4];
            let a = (10, 10);
            let b = (80, 50);
            let mid = (45, 30);
            for marker in [false, true] {
                for width in if marker { MARKER_WIDTHS } else { STROKE_WIDTHS } {
                    let make = |pts| {
                        let color = [0, 0, 0, 255];
                        if marker {
                            Ann::Marker { pts, width, color }
                        } else {
                            Ann::Pen { pts, width, color }
                        }
                    };
                    let ann = make(vec![a, b]);
                    let render = |ann: &Ann| rasterize(&base, 96, 64, std::slice::from_ref(ann));
                    let plain = render(&ann);
                    for points in [vec![b, a], vec![a, mid, b], vec![a, b, b, a, b]] {
                        assert!(plain == render(&make(points)));
                    }
                    let min = if marker { 145 } else { 0 };
                    let mut partial = 0;
                    for (i, p) in plain.as_chunks::<4>().0.iter().enumerate() {
                        assert!(p[0] >= min);
                        assert_eq!(p[3], 255);
                        if p[0] != 255 {
                            assert!(hit(&ann, ((i % 96) as i32, (i / 96) as i32), 0));
                            if p[0] > min {
                                partial += 1;
                            }
                        }
                    }
                    assert!(partial > 30);
                    if marker {
                        let crossing = make(vec![a, b, (80, 10), (10, 50)]);
                        let index = 4 * (30 * 96 + 45);
                        assert_eq!(render(&crossing)[index], 145);
                        assert!(rasterize(&base, 96, 64, &[ann, crossing])[index] < 145);
                    }
                }
            }
        }
        #[test]
        fn clipped_and_repeated_dots_share_the_same_edge() {
            let base = vec![255; 32 * 32 * 4];
            for point in [(0, 0), (31, 31), (-2, 16), (15, 15), (i32::MIN, i32::MAX)] {
                let dot = |n| {
                    rasterize(
                        &base,
                        32,
                        32,
                        &[Ann::Pen {
                            pts: vec![point; n],
                            width: 7,
                            color: [0, 0, 0, 255],
                        }],
                    )
                };
                assert!(dot(0) == base);
                assert!(dot(1) == dot(2) && dot(2) == dot(3));
            }
            let extreme = Ann::Marker {
                pts: vec![(i32::MIN, i32::MIN), (0, 0), (i32::MAX, i32::MAX)],
                width: u32::MAX,
                color: [0, 0, 0, 255],
            };
            assert!(rasterize(&base, 32, 32, &[extreme])
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [145, 145, 145, 255]));
        }
    }
    #[test]
    fn stroke_and_marker_levels_paint_their_width() {
        let bg = [255, 255, 255, 255];
        let (cw, ch) = (61u32, 41u32);
        let column_run =
            |buf: &[u8], x: u32| (0..ch).filter(|y| px(buf, cw, x, *y) != bg).count() as u32;
        for (level, width) in STROKE_WIDTHS.iter().enumerate() {
            let out = rasterize(
                &canvas(cw, ch, bg),
                cw,
                ch,
                &[Ann::Line {
                    a: (5, 20),
                    b: (55, 20),
                    color: [0, 0, 0, 255],
                    width: *width,
                }],
            );
            assert_eq!(column_run(&out, 30), *width, "line level {level}");
            assert_eq!(*width, stroke_width(level));
        }
        for (level, width) in MARKER_WIDTHS.iter().enumerate() {
            let out = rasterize(
                &canvas(cw, ch, bg),
                cw,
                ch,
                &[Ann::Marker {
                    pts: vec![(5, 20), (55, 20)],
                    color: [255, 0, 0, 255],
                    width: *width,
                }],
            );
            assert_eq!(column_run(&out, 30), *width, "marker level {level}");
            assert_eq!(*width, marker_width(level));
        }
        // Why the tables hold only odd numbers: an even 6 paints 7 px.
        let even = rasterize(
            &canvas(cw, ch, bg),
            cw,
            ch,
            &[Ann::Line {
                a: (5, 20),
                b: (55, 20),
                color: [0, 0, 0, 255],
                width: 6,
            }],
        );
        assert_eq!(column_run(&even, 30), 7);
    }

    #[test]
    fn arrow_head_grows_with_the_stroke_level() {
        let bg = [255, 255, 255, 255];
        let mut heights = Vec::new();
        for level in [0usize, 2] {
            let out = rasterize(
                &canvas(61, 61, bg),
                61,
                61,
                &[Ann::Arrow {
                    a: (5, 30),
                    b: (55, 30),
                    color: [0, 0, 0, 255],
                    width: STROKE_WIDTHS[level],
                }],
            );
            let painted = (0..61)
                .flat_map(|y| (0..61).map(move |x| (x, y)))
                .filter(|(x, y)| px(&out, 61, *x, *y) != bg)
                .map(|(_, y)| y)
                .collect::<Vec<u32>>();
            let height = painted.iter().max().unwrap() - painted.iter().min().unwrap() + 1;
            heights.push(height);
        }
        assert!(heights[0] < heights[1], "{heights:?}");
        assert!(
            heights[1] > STROKE_WIDTHS[2],
            "the head must be wider than the shaft: {heights:?}"
        );
    }

    #[test]
    fn text_levels_grow_and_bad_sizes_are_clamped() {
        assert_eq!(text_size(0), 14);
        assert_eq!(text_size(2), 32);
        assert_eq!(text_size(usize::MAX), 32);
        assert_eq!(clamp_text(0), MIN_TEXT_SIZE);
        assert_eq!(clamp_text(u32::MAX), MAX_TEXT_SIZE);
        let bg = [255, 255, 255, 255];
        // Without a system font nothing is painted; the clamp guarantees above
        // still hold and no glyph metrics can be measured.
        if font_path().is_none() {
            return;
        }
        let ink_box = |size: u32, text: &str| {
            let out = rasterize(
                &canvas(240, 140, bg),
                240,
                140,
                &[Ann::Text {
                    pos: (10, 20),
                    text: text.to_string(),
                    color: [0, 0, 0, 255],
                    size,
                }],
            );
            let mut bbox: Option<(u32, u32)> = None;
            for y in 0..140u32 {
                for x in 0..240u32 {
                    if px(&out, 240, x, y) != bg {
                        bbox = Some(match bbox {
                            None => (y, y),
                            Some((y0, y1)) => (y0.min(y), y1.max(y)),
                        });
                    }
                }
            }
            bbox
        };
        let mut heights = Vec::new();
        let font = fontdue::Font::from_bytes(
            std::fs::read(font_path().unwrap()).unwrap(),
            fontdue::FontSettings::default(),
        )
        .unwrap();
        for level in 0..3 {
            let size = text_size(level);
            let (y0, y1) = ink_box(size, "H").expect("glyph painted");
            let height = y1 - y0 + 1;
            // The click point anchors the top of the line box, not the cap:
            // recover the baseline from the painted ink and check the ascent
            // above it lands on y = 20.
            let (metrics, bitmap) = font.rasterize('H', size as f32);
            let first = (0..metrics.height)
                .find(|y| (0..metrics.width).any(|x| bitmap[y * metrics.width + x] > 0))
                .expect("ink in the glyph bitmap") as i32;
            let baseline = y0 as i32 + (metrics.height as i32 - 1 - first);
            let ascent = font
                .horizontal_line_metrics(size as f32)
                .expect("vertical metrics")
                .ascent
                .round() as i32;
            assert_eq!(
                baseline - ascent,
                20,
                "the line-box top must sit on the click point at {size} px"
            );
            assert!(
                height >= size * 6 / 10 && height <= size,
                "size {size} painted {height} px"
            );
            heights.push(height);
        }
        assert!(
            heights[0] < heights[1] && heights[1] < heights[2],
            "{heights:?}"
        );
        // Size 0 falls back to the minimum instead of drawing nothing, and a
        // hostile size is clamped before it reaches the glyph rasterizer.
        assert!(ink_box(0, "H").is_some());
        assert!(ink_box(u32::MAX, "A").is_some());
        // Empty text paints nothing at all.
        let empty = rasterize(
            &canvas(40, 40, bg),
            40,
            40,
            &[Ann::Text {
                pos: (5, 5),
                text: String::new(),
                color: [0, 0, 0, 255],
                size: 20,
            }],
        );
        assert_eq!(empty, canvas(40, 40, bg));
    }

    /// Extreme coordinates must land outside the image instead of overflowing:
    /// `pos.1 + ascent` panicked in a debug build at `i32::MAX` and wrapped to a
    /// negative row in release. Saturating arithmetic keeps both cases a silent
    /// no-paint, so the exported image is identical either way.
    #[test]
    fn text_at_extreme_positions_paints_nothing() {
        if font_path().is_none() {
            return;
        }
        let bg = [255, 255, 255, 255];
        for pos in [(i32::MAX, i32::MAX), (i32::MIN, i32::MIN)] {
            let out = rasterize(
                &canvas(8, 8, bg),
                8,
                8,
                &[Ann::Text {
                    pos,
                    text: "H".to_string(),
                    color: [0, 0, 0, 255],
                    size: 32,
                }],
            );
            assert_eq!(out, canvas(8, 8, bg), "painted at {pos:?}");
        }
    }

    #[test]
    fn rasterize_ignores_a_mismatched_buffer() {
        let line = [Ann::Line {
            a: (0, 0),
            b: (9, 9),
            color: [0, 0, 0, 255],
            width: 3,
        }];
        let short = vec![7u8; 30];
        assert_eq!(rasterize(&short, 10, 10, &line), short);
        let long = vec![9u8; 10 * 10 * 4 + 4];
        assert_eq!(rasterize(&long, 10, 10, &line), long);
        // The exact buffer is still painted.
        let exact = canvas(10, 10, [255, 255, 255, 255]);
        assert_ne!(rasterize(&exact, 10, 10, &line), exact);
    }

    /// Selection needs a click to land on thin strokes (with slack), on the
    /// whole box of area tools, and on the topmost annotation only.
    #[test]
    fn hits_land_on_the_topmost_annotation() {
        let pen = Ann::Pen {
            pts: vec![(10, 10), (30, 10)],
            color: [0, 0, 0, 255],
            width: 1,
        };
        // On the line, one pixel beside it with no slack, and with slack.
        assert!(hit(&pen, (20, 10), 0));
        assert!(
            !hit(&pen, (20, 11), 0),
            "a 1 px stroke is half a pixel wide on each side"
        );
        assert!(!hit(&pen, (20, 13), 0));
        assert!(hit(&pen, (20, 12), 2));
        // The endpoints are covered even for a one-point stroke.
        assert!(hit(&pen, (10, 10), 0));
        assert!(hit(&pen, (30, 10), 0));
        // A click beyond the segment, not beside it.
        assert!(!hit(&pen, (40, 10), 0));

        // Reversed drags normalise, so a left-to-right click still lands.
        let rect = Ann::Rect {
            a: (60, 60),
            b: (20, 40),
            color: [0, 0, 0, 255],
            width: 3,
        };
        assert_eq!(bounds(&rect), ((20, 40), (60, 60)));
        // Picking follows the ink: the stroke answers, the hollow middle does
        // not, so a frame does not swallow what is drawn inside it.
        assert!(hit(&rect, (20, 50), 0));
        assert!(!hit(&rect, (40, 50), 0), "the hollow middle is not the ink");
        // A 3 px stroke is painted across 18.5..21.5, so 19 is ink and 18 is
        // not until the slack widens the band to 17.5.
        assert!(hit(&rect, (19, 50), 0), "the stroke straddles the bounds");
        assert!(!hit(&rect, (18, 50), 0));
        assert!(hit(&rect, (18, 50), 1));

        // A badge answers inside its disc and not in the box corner.
        let badge = Ann::Badge {
            pos: (100, 100),
            number: 9,
            color: [0, 0, 0, 255],
        };
        let r = badge_radius(9);
        assert!(hit(&badge, (100 + r - 1, 100), 0));
        assert!(!hit(&badge, (100 + r + 1, 100), 0));
        assert!(!hit(&badge, (100 + r, 100 + r), 0), "corner is outside");

        // Topmost wins, and an empty list answers None.
        let low = Ann::Blur {
            level: 1,
            a: (0, 0),
            b: (50, 50),
        };
        let high = Ann::Pixelate {
            level: 1,
            a: (10, 10),
            b: (20, 20),
        };
        let anns = [low, high, rect];
        assert_eq!(hit_top(&anns, (15, 15), 0), Some(1));
        assert_eq!(hit_top(&anns, (5, 5), 0), Some(0));
        assert_eq!(hit_top(&anns, (400, 400), 0), None);
        assert_eq!(hit_top(&[], (0, 0), 0), None);
    }

    /// Text selectability is a box around the drawn line, clamped like the
    /// exporter clamps the size, and an empty string still has a grab area.
    #[test]
    fn text_hits_use_the_clamped_box() {
        let t = Ann::Text {
            pos: (10, 10),
            text: "Hi".to_string(),
            color: [0, 0, 0, 255],
            size: 20,
        };
        let (lo, hi) = bounds(&t);
        assert_eq!(lo, (10, 10));
        assert_eq!(hi, (10 + 24, 10 + 20), "2 chars at 0.6 em each");
        assert!(hit(&t, (15, 15), 0));
        assert!(!hit(&t, (60, 15), 0));
        // A hostile size cannot push the box past the clamp.
        let huge = Ann::Text {
            pos: (10, 10),
            text: "Hi".to_string(),
            color: [0, 0, 0, 255],
            size: u32::MAX,
        };
        assert_eq!(bounds(&huge).1 .1 - 10, MAX_TEXT_SIZE as i32);
        // No panics at the extremes of the coordinate space.
        for p in [(i32::MAX, i32::MAX), (i32::MIN, i32::MIN)] {
            let _ = hit(&t, p, 0);
            let _ = hit(&pen_like(), p, 0);
        }
    }

    fn pen_like() -> Ann {
        Ann::Line {
            a: (i32::MIN, i32::MIN),
            b: (i32::MAX, i32::MAX),
            color: [0, 0, 0, 255],
            width: 3,
        }
    }

    /// Coordinates are i32 and gestures can reach the edges, so every sum in
    /// bounds/translate must saturate instead of wrapping or panicking.
    #[test]
    fn hit_testing_stays_inside_the_i32_space() {
        // A badge stamped on the right edge keeps an ordered box and does not
        // claim space at i32::MIN.
        let badge = Ann::Badge {
            pos: (i32::MAX, 0),
            number: 9,
            color: [0, 0, 0, 255],
        };
        let (lo, hi) = bounds(&badge);
        assert!(lo.0 <= hi.0, "box stays ordered: {lo:?}..{hi:?}");
        assert_eq!(hi.0, i32::MAX);

        // Text in the far corner: no panic, and the box does not invert.
        let text = Ann::Text {
            pos: (i32::MAX, i32::MAX),
            text: "Hi".to_string(),
            color: [0, 0, 0, 255],
            size: 20,
        };
        let (lo, hi) = bounds(&text);
        assert!(lo.0 <= hi.0 && lo.1 <= hi.1, "{lo:?}..{hi:?}");
        assert_eq!(hi, (i32::MAX, i32::MAX));

        // A badge in the opposite corner is nowhere near a click at the top
        // right: the squared distance must not wrap to a small number.
        let corner = Ann::Badge {
            pos: (i32::MIN, i32::MIN),
            number: 1,
            color: [0, 0, 0, 255],
        };
        assert!(!hit(&corner, (i32::MAX, i32::MAX), 0));
        assert!(!hit(&corner, (i32::MAX, i32::MAX), 200));

        // Translating at the wall saturates, and the box follows the wall.
        let mut line = Ann::Line {
            a: (i32::MAX, 7),
            b: (i32::MAX, 7),
            color: [0, 0, 0, 255],
            width: 3,
        };
        line.translate(10, 5);
        assert_eq!(bounds(&line), ((i32::MAX, 12), (i32::MAX, 12)));
    }

    /// Half of an outline's stroke is painted outside its bounding box, so a
    /// pick gate that only looks inside `bounds` loses that half. Compare
    /// `hit` against the pixels `rasterize` actually painted: every ink pixel
    /// of a thick rectangle and circle must be selectable.
    #[test]
    fn thick_outlines_are_pickable_over_their_painted_ink() {
        let (w, h) = (200u32, 200u32);
        let base = vec![255u8; (w * h * 4) as usize];
        for width in [3u32, 7] {
            let rect = Ann::Rect {
                a: (40, 40),
                b: (160, 160),
                color: [0, 0, 0, 255],
                width,
            };
            let circle = Ann::Circle {
                a: (40, 40),
                b: (160, 160),
                color: [0, 0, 0, 255],
                width,
            };
            for ann in [rect, circle] {
                let img = rasterize(&base, w, h, std::slice::from_ref(&ann));
                let (mut ink, mut missed, mut worst) = (0u32, 0u32, (0i32, 0i32));
                for y in 0..h as i32 {
                    for x in 0..w as i32 {
                        let at = ((y as u32 * w + x as u32) * 4) as usize;
                        if img[at] == 255 && img[at + 1] == 255 && img[at + 2] == 255 {
                            continue;
                        }
                        ink += 1;
                        if !hit(&ann, (x, y), 0) {
                            missed += 1;
                            worst = (x, y);
                        }
                    }
                }
                assert!(ink > 0, "nothing was painted for width {width}");
                assert_eq!(
                    missed, 0,
                    "width {width}: {missed} of {ink} ink pixels unpickable, first at {worst:?}"
                );
            }
        }
    }

    /// A circle or rect spanning the whole coordinate space must still be
    /// hit-tested with a real centre and real radii. `(lo.0 + hi.0) as f64`
    /// wrapped here, so the whole gesture used to be unpickable.
    #[test]
    fn an_outline_across_the_whole_space_still_answers() {
        let a = (i32::MIN, i32::MIN);
        let b = (i32::MAX, i32::MAX);
        let circle = Ann::Circle {
            a,
            b,
            color: [0, 0, 0, 255],
            width: 3,
        };
        assert!(
            !hit(&circle, (0, 0), 0),
            "the hollow centre is not the outline"
        );
        assert!(
            hit(&circle, (i32::MAX, 0), 0),
            "the right edge lies on the outline"
        );

        let rect = Ann::Rect {
            a,
            b,
            color: [0, 0, 0, 255],
            width: 3,
        };
        assert!(!hit(&rect, (0, 0), 0), "the hollow inside is not the edge");
        assert!(hit(&rect, (i32::MAX, 0), 0), "the border is");

        // Every corner of the space answers without panicking, with slack too.
        for p in [a, b, (0, i32::MIN), (i32::MIN, 0)] {
            let _ = hit(&circle, p, 3);
            let _ = hit(&rect, p, 3);
        }
    }

    /// The selection box of text is an estimate in em, and it has to be wide
    /// enough for wide glyphs: at half an em the box of `WWW` covered 48 px of
    /// the 88 px of ink the font actually paints at size 32.
    #[test]
    fn a_wide_word_is_selectable_across_most_of_its_ink() {
        let t = Ann::Text {
            pos: (0, 0),
            text: "WWW".to_string(),
            color: [0, 0, 0, 255],
            size: 32,
        };
        let (lo, hi) = bounds(&t);
        let w = hi.0 - lo.0;
        assert!(w >= 57, "3 chars at 0.6 em of 32 px, got {w}");
        assert!(
            w as f64 >= 0.55 * 88.0,
            "at least 55 % of the 88 px of ink, got {w}"
        );
        // The right part of the word answers a click now, and the box still
        // stops before the next word would start.
        assert!(hit(&t, (50, 16), 0));
        assert!(!hit(&t, (60, 16), 0));
    }

    /// Arrow heads paint their barbs 7–22 px off the shaft, so the shaft band
    /// alone leaves the head unselectable; a line with the same endpoints has
    /// no head and must stay picky.
    #[test]
    fn an_arrow_head_is_selectable_and_a_plain_line_is_not() {
        let a = (40, 40);
        let b = (40, 140);
        for width in [1u32, 3, 7] {
            let arrow = Ann::Arrow {
                a,
                b,
                color: [0, 0, 0, 255],
                width,
            };
            let line = Ann::Line {
                a,
                b,
                color: [0, 0, 0, 255],
                width,
            };
            let off = (0.35 * (10.0 + 3.0 * width as f64)).round() as i32;
            assert!(
                off as f64 > width as f64 / 2.0,
                "the probe must sit outside the shaft band"
            );
            let p = (b.0 + off, b.1);
            assert!(
                hit(&arrow, p, 0),
                "{off} px sideways of the head, w={width}"
            );
            assert!(!hit(&line, p, 0), "a line has no head, w={width}");
        }
        // The disc is a disc: a click straight past the tip also lands, while
        // a click that far away sideways and along does not.
        let arrow = Ann::Arrow {
            a,
            b,
            color: [0, 0, 0, 255],
            width: 3,
        };
        assert!(hit(&arrow, (40, 146), 0), "just past the tip");
        assert!(!hit(&arrow, (40, 160), 0), "well past the tip");
        // Extreme geometry must not panic while doing so.
        let hostile = Ann::Arrow {
            a: (i32::MIN, i32::MIN),
            b: (i32::MAX, i32::MAX),
            color: [0, 0, 0, 255],
            width: u32::MAX,
        };
        for p in [(i32::MIN, i32::MAX), (i32::MAX, i32::MIN), (0, 0)] {
            let _ = hit(&hostile, p, 0);
        }
    }
}
