//! Windows capture: GDI BitBlt per monitor (+ optional cursor). windows-sys raw API.

use super::{Capture, CapturedMonitor, Monitor};
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, TRUE};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    EnumDisplayMonitors, GetDC, GetDIBits, GetMonitorInfoW, ReleaseDC, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, MONITORINFOEXW, SRCCOPY,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DrawIconEx, GetCursorInfo, GetIconInfo, GetSystemMetrics, CURSORINFO, ICONINFO, SM_CXSCREEN,
    SM_CYSCREEN,
};

use windows_sys::Win32::Graphics::Gdi::HMONITOR;

struct MonList(Vec<Monitor>);

fn dpi_scale() -> f32 {
    let dpi = unsafe { GetDpiForSystem() };
    if dpi == 0 {
        1.0
    } else {
        dpi as f32 / 96.0
    }
}

unsafe extern "system" fn enum_cb(
    hmon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let list = &mut *(data as *mut MonList);
    let mut mi: MONITORINFOEXW = std::mem::zeroed();
    mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(hmon, &mut mi.monitorInfo as *mut _) != 0 {
        let r = mi.monitorInfo.rcMonitor;
        list.0.push(Monitor {
            left: r.left,
            top: r.top,
            width: (r.right - r.left) as u32,
            height: (r.bottom - r.top) as u32,
        });
    }
    TRUE
}

pub fn capture(capture_cursor: bool) -> Result<Capture, String> {
    let mut mon_list = MonList(Vec::new());
    unsafe {
        EnumDisplayMonitors(
            HDC::default(),
            std::ptr::null_mut(),
            Some(enum_cb),
            &mut mon_list as *mut MonList as LPARAM,
        );
    }
    if mon_list.0.is_empty() {
        let w = unsafe { GetSystemMetrics(SM_CXSCREEN) } as u32;
        let h = unsafe { GetSystemMetrics(SM_CYSCREEN) } as u32;
        mon_list.0.push(Monitor {
            left: 0,
            top: 0,
            width: w,
            height: h,
        });
    }

    let mut monitors = Vec::new();
    for m in &mon_list.0 {
        let rgba = unsafe { grab_monitor(m, capture_cursor) }?;
        monitors.push(CapturedMonitor { monitor: *m, rgba });
    }

    let left = mon_list.0.iter().map(|m| m.left).min().unwrap_or(0);
    let top = mon_list.0.iter().map(|m| m.top).min().unwrap_or(0);
    let right = mon_list
        .0
        .iter()
        .map(|m| m.left + m.width as i32)
        .max()
        .unwrap_or(0);
    let bottom = mon_list
        .0
        .iter()
        .map(|m| m.top + m.height as i32)
        .max()
        .unwrap_or(0);
    let virt = Monitor {
        left,
        top,
        width: (right - left) as u32,
        height: (bottom - top) as u32,
    };

    virt.bytes().ok_or("Invalid desktop size")?;
    Ok(Capture {
        monitors,
        virt,
        scale: dpi_scale(),
    })
}

unsafe fn grab_monitor(m: &Monitor, capture_cursor: bool) -> Result<Vec<u8>, String> {
    let len = m.bytes().ok_or("Invalid monitor size")?;
    let screen_dc = GetDC(HWND::default());
    if screen_dc.is_null() {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let mem_dc = CreateCompatibleDC(screen_dc);
    let bmp: HBITMAP = CreateCompatibleBitmap(screen_dc, m.width as i32, m.height as i32);
    let result = (|| {
        if mem_dc.is_null() || bmp.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let old = SelectObject(mem_dc, bmp as HGDIOBJ);
        if old.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let copied = BitBlt(
            mem_dc,
            0,
            0,
            m.width as i32,
            m.height as i32,
            screen_dc,
            m.left,
            m.top,
            SRCCOPY,
        );

        if capture_cursor {
            draw_cursor(mem_dc, m);
        }

        SelectObject(mem_dc, old);
        if copied == 0 {
            return Err("BitBlt failed".to_owned());
        }
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = m.width as i32;
        bi.bmiHeader.biHeight = -(m.height as i32); // top-down
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;

        let mut buf = vec![0; len];
        let rows = GetDIBits(
            mem_dc,
            bmp,
            0,
            m.height,
            buf.as_mut_ptr() as *mut core::ffi::c_void,
            &mut bi,
            DIB_RGB_COLORS,
        );

        if rows != m.height as i32 {
            return Err(format!("GetDIBits: {rows}/{}", m.height));
        }
        for p in buf.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
            p[3] = 255;
        }
        Ok(buf)
    })();
    if !bmp.is_null() {
        DeleteObject(bmp);
    }
    if !mem_dc.is_null() {
        DeleteDC(mem_dc);
    }
    ReleaseDC(HWND::default(), screen_dc);
    result
}

unsafe fn draw_cursor(mem_dc: HDC, m: &Monitor) {
    let mut ci: CURSORINFO = std::mem::zeroed();
    ci.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
    if GetCursorInfo(&mut ci) != 0 && (ci.flags & 1) != 0 {
        let mut info: ICONINFO = std::mem::zeroed();
        if GetIconInfo(ci.hCursor, &mut info) != 0 {
            let x = ci.ptScreenPos.x - m.left - info.xHotspot as i32;
            let y = ci.ptScreenPos.y - m.top - info.yHotspot as i32;
            DrawIconEx(mem_dc, x, y, ci.hCursor, 0, 0, 0, Default::default(), 3);
            for h in [info.hbmMask, info.hbmColor] {
                if !h.is_null() {
                    DeleteObject(h);
                }
            }
        }
    }
}
