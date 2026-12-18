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
        let Some(len) = rect.bytes().filter(|_| rect.fits(self.virt)) else {
            return Vec::new();
        };
        let mut out = vec![0; len];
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
