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
        a: (i32, i32),
        b: (i32, i32),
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
        let shift = |p: &mut (i32, i32)| {
            p.0 += dx;
            p.1 += dy;
        };
        match self {
            Self::Pen { pts, .. } | Self::Marker { pts, .. } => pts.iter_mut().for_each(shift),
            Self::Text { pos, .. } => shift(pos),
            Self::Line { a, b, .. }
            | Self::Arrow { a, b, .. }
            | Self::Circle { a, b, .. }
            | Self::Rect { a, b, .. }
            | Self::Blur { a, b } => {
                shift(a);
                shift(b);
            }
        }
    }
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
    for dy in -r..=r {
        for dx in -r..=r {
            if dx * dx + dy * dy <= r * r {
                put_px(buf, w, h, cx + dx, cy + dy, c);
            }
        }
    }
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
    let dx = (x1 - x0).abs();
    let dy = (y1 - y0).abs();
    let sx: i32 = if x0 < x1 { 1 } else { -1 };
    let sy: i32 = if y0 < y1 { 1 } else { -1 };
    let mut err = dx - dy;
    let mut x = x0;
    let mut y = y0;
    loop {
        if r == 0 {
            put_px(buf, w, h, x, y, c);
        } else {
            draw_disc(buf, w, h, x, y, r, c);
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

fn draw_ellipse_outline(
    buf: &mut [u8],
    w: usize,
    h: usize,
    a: (i32, i32),
    b: (i32, i32),
    width: u32,
    c: [u8; 4],
) {
    let cx = ((a.0 + b.0) / 2) as f64;
    let cy = ((a.1 + b.1) / 2) as f64;
    let rx = ((a.0 - b.0).abs() / 2) as f64;
    let ry = ((a.1 - b.1).abs() / 2) as f64;
    if rx < 1.0 || ry < 1.0 {
        return;
    }
    let steps = ((rx.max(ry) * 8.0) as i32).max(64);
    let mut prev: Option<(i32, i32)> = None;
    for i in 0..=steps {
        let t = i as f64 * 2.0 * std::f64::consts::PI / steps as f64;
        let x = (cx + rx * t.cos()).round() as i32;
        let y = (cy + ry * t.sin()).round() as i32;
        if let Some(p) = prev {
            draw_line(buf, w, h, p.0, p.1, x, y, width, c);
        }
        prev = Some((x, y));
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
    draw_line(buf, w, h, a.0, a.1, b.0, b.1, width, c);
    // head: two lines back from b at +-25 deg
    let dx = (b.0 - a.0) as f64;
    let dy = (b.1 - a.1) as f64;
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let ux = dx / len;
    let uy = dy / len;
    let hl = (10.0 + 3.0 * width as f64) as i32;
    for ang in [2.6f64, -2.6f64] {
        let cos = ang.cos();
        let sin = ang.sin();
        let hx = (ux * cos - uy * sin) * hl as f64;
        let hy = (ux * sin + uy * cos) * hl as f64;
        draw_line(
            buf,
            w,
            h,
            b.0,
            b.1,
            (b.0 as f64 + hx) as i32,
            (b.1 as f64 + hy) as i32,
            width,
            c,
        );
    }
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
    let mut x = pos.0;
    // 'H' has no descender: its bitmap height ≈ cap height above the baseline
    let cap_h = font.rasterize('H', size as f32).0.height as i32;
    let baseline = pos.1 + cap_h;
    for ch in text.chars() {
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
                let px = x + metrics.xmin + xx as i32;
                let py = baseline - (metrics.ymin + gh as i32 - 1 - yy as i32);
                let mut cc = c;
                cc[3] = (c[3] as u16 * alpha as u16 / 255) as u8;
                put_px(buf, w, h, px, py, cc);
            }
        }
        x += metrics.advance_width as i32;
    }
}

/// Rasterize annotations over a copy of `base` (RGBA8, w*h).
pub fn rasterize(base: &[u8], w: u32, h: u32, anns: &[Ann]) -> Vec<u8> {
    let mut buf = base.to_vec();
    for a in anns {
        match a {
            Ann::Pen { pts, color, width } | Ann::Marker { pts, color, width } => {
                let stroke = |pixels: &mut [u8], ink| {
                    if let [p] = pts.as_slice() {
                        draw_disc(
                            pixels,
                            w as usize,
                            h as usize,
                            p.0,
                            p.1,
                            (*width / 2) as i32,
                            ink,
                        );
                    }
                    for p in pts.windows(2) {
                        draw_line(
                            pixels, w as usize, h as usize, p[0].0, p[0].1, p[1].0, p[1].1, *width,
                            ink,
                        );
                    }
                };
                if matches!(a, Ann::Marker { .. }) {
                    // Composite once per stroke, not once per overlapping brush stamp.
                    let mut mask = vec![0; buf.len()];
                    stroke(&mut mask, [255; 4]);
                    for (dst, m) in buf
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .zip(mask.as_chunks::<4>().0)
                    {
                        if m[3] > 0 {
                            let a = u32::from(color[3].min(110));
                            for i in 0..3 {
                                dst[i] = ((u32::from(color[i]) * a + u32::from(dst[i]) * (255 - a))
                                    / 255) as u8;
                            }
                        }
                    }
                } else {
                    stroke(&mut buf, *color);
                }
            }
            Ann::Blur { a, b } => {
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
                        6,
                    );
                }
            }
            Ann::Line { a, b, color, width } => draw_line(
                &mut buf, w as usize, h as usize, a.0, a.1, b.0, b.1, *width, *color,
            ),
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
