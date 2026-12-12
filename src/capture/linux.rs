//! X11 native layout (visual depth and physical bits per pixel may differ).
use super::{Capture, CapturedMonitor, Monitor};
use x11rb::{connection::Connection, image::Image, protocol::xfixes::ConnectionExt};
fn channel(v: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let v = u64::from(v & mask);
    let mask = u64::from(mask);
    ((v * 255 + mask / 2) / mask) as u8
}
pub fn capture(cursor: bool) -> Result<Capture, String> {
    run(cursor).map_err(|e| e.to_string())
}
fn run(cursor: bool) -> Result<Capture, Box<dyn std::error::Error>> {
    if std::env::var("XDG_SESSION_TYPE").is_ok_and(|v| v == "wayland") {
        return Err("Screen capture requires an X11 session".into());
    }
    let (conn, n) = x11rb::connect(None)?;
    let screen = &conn.setup().roots[n];
    let (w, h) = (screen.width_in_pixels, screen.height_in_pixels);
    let virt = Monitor {
        left: 0,
        top: 0,
        width: w.into(),
        height: h.into(),
    };
    let len = virt.bytes().ok_or("Invalid screen size")?;
    let (img, id) = Image::get(&conn, screen.root, 0, 0, w, h)?;
    let v = screen
        .allowed_depths
        .iter()
        .flat_map(|d| &d.visuals)
        .find(|v| v.visual_id == id)
        .ok_or("Unknown X11 visual")?;
    if v.red_mask == 0 || v.green_mask == 0 || v.blue_mask == 0 {
        return Err("Indexed X11 visual unsupported".into());
    }
    let mut rgba = Vec::with_capacity(len);
    for y in 0..h {
        for x in 0..w {
            let px = img.get_pixel(x, y);
            rgba.extend_from_slice(&[
                channel(px, v.red_mask),
                channel(px, v.green_mask),
                channel(px, v.blue_mask),
                255,
            ]);
        }
    }
    if cursor {
        conn.xfixes_query_version(5, 0)?.reply()?;
        let cur = conn.xfixes_get_cursor_image()?.reply()?;
        for (i, &pixel) in cur.cursor_image.iter().enumerate() {
            let x = i32::from(cur.x) - i32::from(cur.xhot) + (i % usize::from(cur.width)) as i32;
            let y = i32::from(cur.y) - i32::from(cur.yhot) + (i / usize::from(cur.width)) as i32;
            if x < 0 || x >= i32::from(w) || y < 0 || y >= i32::from(h) {
                continue;
            }
            let k = (y as usize * w as usize + x as usize) * 4;
            for (p, shift) in rgba[k..k + 3].iter_mut().zip([16, 8, 0]) {
                *p = (((pixel >> shift) & 255) + u32::from(*p) * (255 - (pixel >> 24)) / 255)
                    .min(255) as u8;
            }
        }
    }
    Ok(Capture {
        monitors: vec![CapturedMonitor {
            monitor: virt,
            rgba,
        }],
        virt,
        scale: 1.0,
    })
}
#[test]
fn native_masks() {
    assert_eq!(channel(0xf800, 0xf800), 255);
    assert_eq!(channel(0x200, 0x3ff), 128);
    assert_eq!(channel(0x9900, 0xff00), 153);
}
