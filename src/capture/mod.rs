//! Screen capture: all monitors, RGBA8, optional cursor burn-in.

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Monitor {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
}

impl Monitor {
    pub fn fits(self, b: Self) -> bool {
        self.width > 0
            && self.height > 0
            && self.left >= b.left
            && self.top >= b.top
            && i64::from(self.left) + i64::from(self.width)
                <= i64::from(b.left) + i64::from(b.width)
            && i64::from(self.top) + i64::from(self.height)
                <= i64::from(b.top) + i64::from(b.height)
    }
    pub fn bytes(self) -> Option<usize> {
        (self.width as usize)
            .checked_mul(self.height as usize)?
            .checked_mul(4)
            .filter(|n| *n > 0 && *n <= 1024 * 1024 * 1024)
    }
}
/// One captured monitor: physical-pixel rect + RGBA8 top-down pixels.
pub struct CapturedMonitor {
    pub monitor: Monitor,
    pub rgba: Vec<u8>,
}

pub struct Capture {
    pub monitors: Vec<CapturedMonitor>,
    /// Virtual screen bounding box in physical pixels.
    pub virt: Monitor,
    /// pixels_per_point of the primary monitor (for UI scaling).
    pub scale: f32,
}

impl Capture {
    /// Copy of pixels inside `rect` (virtual-screen coordinates), RGBA8.
    pub fn crop(&self, rect: Monitor) -> Vec<u8> {
        self.crop_into(rect, Vec::new())
    }

    /// Reuse a previous preview allocation, never its annotated pixels.
    pub fn crop_into(&self, rect: Monitor, mut out: Vec<u8>) -> Vec<u8> {
        let Some(len) = rect.bytes().filter(|_| rect.fits(self.virt)) else {
            return Vec::new();
        };
        out.clear();
        // The last overlapping output wins in the compositor below. If it
        // covers the entire crop we can skip clearing and compositing.
        if let Some(source) = self.monitors.iter().rev().find(|source| {
            let m = source.monitor;
            let dx = i64::from(rect.left) - i64::from(m.left);
            let dy = i64::from(rect.top) - i64::from(m.top);
            dx < i64::from(m.width)
                && dx > -i64::from(rect.width)
                && dy < i64::from(m.height)
                && dy > -i64::from(rect.height)
        }) {
            let m = source.monitor;
            if rect.fits(m) && m.bytes() == Some(source.rgba.len()) {
                let stride = m.width as usize * 4;
                let row = rect.width as usize * 4;
                let start =
                    (rect.top - m.top) as usize * stride + (rect.left - m.left) as usize * 4;
                out.reserve(len);
                if row == stride {
                    out.extend_from_slice(&source.rgba[start..start + len]);
                } else {
                    for y in 0..rect.height as usize {
                        let offset = start + y * stride;
                        out.extend_from_slice(&source.rgba[offset..offset + row]);
                    }
                }
                return out;
            }
        }
        out.resize(len, 0);
        for p in out.as_chunks_mut::<4>().0 {
            p[3] = 255;
        }
        for m in &self.monitors {
            let x0 = rect.left.max(m.monitor.left);
            let y0 = rect.top.max(m.monitor.top);
            let x1 = (rect.left + rect.width as i32).min(m.monitor.left + m.monitor.width as i32);
            let y1 = (rect.top + rect.height as i32).min(m.monitor.top + m.monitor.height as i32);
            if x0 >= x1 || y0 >= y1 {
                continue;
            }
            for y in y0..y1 {
                let sy = (y - m.monitor.top) as usize;
                let src_off = (sy * m.monitor.width as usize + (x0 - m.monitor.left) as usize) * 4;
                let dst_y = (y - rect.top) as usize;
                let dst_off = (dst_y * rect.width as usize + (x0 - rect.left) as usize) * 4;
                out[dst_off..dst_off + ((x1 - x0) as usize) * 4]
                    .copy_from_slice(&m.rgba[src_off..src_off + ((x1 - x0) as usize) * 4]);
            }
        }
        out
    }
    /// Single RGBA image of the whole virtual screen (monitors blitted into one buffer).
    pub fn composite(&self) -> (Monitor, Vec<u8>) {
        (self.virt, self.crop(self.virt))
    }
}
#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::capture;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{capture, displays};

#[cfg(test)]
mod crop_tests {
    use super::*;

    #[test]
    fn reused_crop_matches_last_output_and_clears_gaps() {
        let virt = Monitor {
            left: -4,
            top: -2,
            width: 8,
            height: 5,
        };
        let capture = Capture {
            virt,
            scale: 1.,
            monitors: vec![
                CapturedMonitor {
                    monitor: Monitor {
                        width: 5,
                        height: 4,
                        ..virt
                    },
                    rgba: (0..80).collect(),
                },
                CapturedMonitor {
                    monitor: Monitor {
                        left: 0,
                        top: -1,
                        width: 4,
                        height: 3,
                    },
                    rgba: (100..148).collect(),
                },
            ],
        };
        let mut buf = vec![237; 160];
        for left in -4..4 {
            for top in -2..3 {
                for width in 1..=(4 - left) as u32 {
                    for height in 1..=(3 - top) as u32 {
                        let rect = Monitor {
                            left,
                            top,
                            width,
                            height,
                        };
                        buf.fill(237);
                        buf = capture.crop_into(rect, buf);
                        let mut reference = Vec::new();
                        for y in top..top + height as i32 {
                            for x in left..left + width as i32 {
                                let mut pixel = [0, 0, 0, 255];
                                for src in &capture.monitors {
                                    let m = src.monitor;
                                    if (m.left..m.left + m.width as i32).contains(&x)
                                        && (m.top..m.top + m.height as i32).contains(&y)
                                    {
                                        let i = 4
                                            * ((y - m.top) as usize * m.width as usize
                                                + (x - m.left) as usize);
                                        pixel.copy_from_slice(&src.rgba[i..i + 4]);
                                    }
                                }
                                reference.extend_from_slice(&pixel);
                            }
                        }
                        assert_eq!(buf, reference, "{rect:?}");
                    }
                }
            }
        }
        assert!(capture
            .crop_into(Monitor { width: 9, ..virt }, buf)
            .is_empty());
    }
}
