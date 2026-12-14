//! Offline actions: save / clipboard / print. No network anywhere.

use crate::config::Config;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};

pub fn timestamp_name() -> String {
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // UTC, including seconds; collisions are handled by exclusive creation.
    let secs = t % 86400;
    let days = t / 86400;
    let (y, m, d) = days_to_ymd(days);
    let hh = secs / 3600;
    let mm = (secs % 3600) / 60;
    format!(
        "screenshot_{y:04}{m:02}{d:02}_{hh:02}{mm:02}{:02}Z",
        secs % 60
    )
}

fn days_to_ymd(days: u64) -> (u64, u64, u64) {
    // civil from days since epoch (Howard Hinnant's algorithm)
    let z = days + 719468;
    let era = z / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn default_save_dir(cfg: &Config) -> PathBuf {
    if !cfg.general.last_saved_dir.is_empty() {
        return PathBuf::from(&cfg.general.last_saved_dir);
    }
    if let Ok(desktop) = std::env::var("USERPROFILE") {
        let p = PathBuf::from(desktop).join("Desktop");
        if p.is_dir() {
            return p;
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let p = PathBuf::from(home).join("Pictures");
        if p.is_dir() {
            return p;
        }
    }
    Config::config_dir().join("Screenshots")
}

pub fn extension(cfg: &Config) -> &'static str {
    match cfg.formats.format.to_lowercase().as_str() {
        "jpeg" | "jpg" => "jpg",
        "bmp" => "bmp",
        _ => "png",
    }
}

fn check(rgba: &[u8], w: u32, h: u32) -> io::Result<()> {
    if w == 0
        || h == 0
        || (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(4))
            != Some(rgba.len())
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid RGBA dimensions",
        ));
    }
    Ok(())
}
fn encode(mut out: impl Write, rgba: &[u8], w: u32, h: u32, cfg: &Config) -> io::Result<()> {
    use image::{
        codecs::png::{CompressionType, FilterType, PngEncoder},
        ExtendedColorType, ImageEncoder,
    };
    check(rgba, w, h)?;
    match extension(cfg) {
        "jpg" => {
            let rgb: Vec<_> = rgba
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect();
            image::codecs::jpeg::JpegEncoder::new_with_quality(
                &mut out,
                cfg.formats.jpeg_quality.clamp(1, 100),
            )
            .encode(&rgb, w, h, ExtendedColorType::Rgb8)
        }
        "bmp" => image::codecs::bmp::BmpEncoder::new(&mut out).encode(
            rgba,
            w,
            h,
            ExtendedColorType::Rgba8,
        ),
        _ => {
            let compression = match cfg.optimize {
                crate::config::Optimize::Never => CompressionType::Fast,
                _ => CompressionType::Best,
            };
            PngEncoder::new_with_quality(&mut out, compression, FilterType::Adaptive).write_image(
                rgba,
                w,
                h,
                ExtendedColorType::Rgba8,
            )
        }
    }
    .map_err(io::Error::other)?;
    out.flush()
}
fn save_unique(
    dir: &Path,
    stem: &str,
    rgba: &[u8],
    w: u32,
    h: u32,
    cfg: &Config,
) -> io::Result<PathBuf> {
    check(rgba, w, h)?;
    std::fs::create_dir_all(dir)?;
    let mut op = std::fs::OpenOptions::new();
    op.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        op.mode(0o600);
    }
    for i in 0..10000 {
        let suffix = if i == 0 {
            String::new()
        } else {
            format!("_{i}")
        };
        let path = dir.join(format!("{stem}{suffix}.{}", extension(cfg)));
        let f = match op.open(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        if let Err(e) = encode(io::BufWriter::new(f), rgba, w, h, cfg) {
            let _ = std::fs::remove_file(&path);
            return Err(e);
        }
        return Ok(path);
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no unique filename",
    ))
}
pub fn acceptable_dir(path: &Path) -> bool {
    // Reject explicit shares before any stat or create call. The OS may still mount remote storage.
    let value = path.as_os_str().to_string_lossy();
    path.is_absolute() && !value.starts_with("//") && !value.starts_with(r"\\") && !path.is_file()
}
/// Named export is independent from quick-save defaults. Never truncate an existing image
/// during encoding. New destinations use create_new to catch races with other writers.
pub fn save_named(
    path: &Path,
    replace: bool,
    rgba: &[u8],
    w: u32,
    h: u32,
    cfg: &Config,
) -> io::Result<PathBuf> {
    let Some(dir) = path.parent().filter(|d| acceptable_dir(d)) else {
        return Err(io::Error::other("Invalid local folder"));
    };
    let mut export = cfg.clone();
    export.formats.format = match path
        .extension()
        .and_then(|v| v.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => "png",
        Some("jpg" | "jpeg") => "jpeg",
        Some("bmp") => "bmp",
        _ => return Err(io::Error::other("Unsupported image format")),
    }
    .into();
    check(rgba, w, h)?;
    if replace {
        if !std::fs::symlink_metadata(path)?.is_file() {
            return Err(io::Error::other("Expected a regular file"));
        }
        let mut bytes = Vec::new();
        encode(&mut bytes, rgba, w, h, &export)?;
        crate::config::atomic_write(path, &bytes)?;
    } else {
        std::fs::create_dir_all(dir)?;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let file = opts.open(path)?;
        if let Err(e) = encode(io::BufWriter::new(file), rgba, w, h, &export) {
            let _ = std::fs::remove_file(path);
            return Err(e);
        }
    }
    Ok(path.to_owned())
}
pub fn save_crop(rgba: &[u8], w: u32, h: u32, cfg: &Config) -> io::Result<PathBuf> {
    let dir = default_save_dir(cfg);
    if !acceptable_dir(&dir) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected an absolute local folder",
        ));
    }
    save_unique(&dir, &timestamp_name(), rgba, w, h, cfg)
}

#[cfg(windows)]
pub fn copy_to_clipboard(rgba: &[u8], w: u32, h: u32) -> Result<(), String> {
    check(rgba, w, h).map_err(|e| e.to_string())?;
    let mut clip = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clip.set_image(arboard::ImageData {
        width: w as usize,
        height: h as usize,
        bytes: rgba.into(),
    })
    .map_err(|e| e.to_string())
}

// On X11 a live selection owner is required even after the editor closes.
#[cfg(target_os = "linux")]
pub fn copy_to_clipboard(rgba: &[u8], w: u32, h: u32) -> Result<(), String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    check(rgba, w, h).map_err(|e| e.to_string())?;
    let mut child = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
        .arg("clipboard-owner")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut input = child.stdin.take().ok_or("stdin")?;
    let mut output = child.stdout.take().ok_or("stdout")?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    encode(&mut input, rgba, w, h, &Config::default()).map_err(|e| e.to_string())?;
    drop(input);
    let mut ack = [0u8; 1];
    output.read_exact(&mut ack).map_err(|e| e.to_string())?;
    if ack[0] != 1 {
        return Err("Clipboard unavailable".into());
    }
    Ok(())
}
#[cfg(target_os = "linux")]
pub fn own_clipboard() -> Result<(), Box<dyn std::error::Error>> {
    let mut data = vec![];
    std::io::Read::read_to_end(&mut io::stdin().lock(), &mut data)?;
    let img = image::load_from_memory_with_format(&data, image::ImageFormat::Png)?.into_rgba8();
    drop(data);
    let mut clip = arboard::Clipboard::new()?;
    clip.set_image(arboard::ImageData {
        width: img.width() as usize,
        height: img.height() as usize,
        bytes: img.into_raw().into(),
    })?;
    use x11rb::protocol::xproto::ConnectionExt;
    let (conn, _) = x11rb::connect(None)?;
    let atom = conn.intern_atom(false, b"CLIPBOARD")?.reply()?.atom;
    let owner = conn.get_selection_owner(atom)?.reply()?.owner;
    if owner == 0 {
        return Err("No X selection owner".into());
    }
    io::stdout().write_all(&[1])?;
    io::stdout().flush()?;
    while conn.get_selection_owner(atom)?.reply()?.owner == owner {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn print_image(rgba: &[u8], w: u32, h: u32) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let mut c = Command::new("lp")
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let written = encode(
        c.stdin.take().ok_or("lp stdin")?,
        rgba,
        w,
        h,
        &Config::default(),
    );
    let res = c.wait_with_output().map_err(|e| e.to_string())?;
    if !res.status.success() {
        return Err(format!(
            "lp: {} {}",
            res.status,
            String::from_utf8_lossy(&res.stderr)
        ));
    }
    written.map_err(|e| e.to_string())
}
#[cfg(windows)]
pub fn print_image(rgba: &[u8], w: u32, h: u32) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    // The print handler opens the file asynchronously. Keep only our recent jobs.
    let dir = Config::config_dir().join("print-jobs");
    if let Ok(items) = std::fs::read_dir(&dir) {
        for entry in items.flatten() {
            let n = entry.file_name();
            let n = n.to_string_lossy();
            if n.starts_with("job_screenshot_")
                && n.ends_with(".png")
                && entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|m| m.elapsed().ok())
                    .is_some_and(|d| d.as_secs() > 86400)
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    let tmp = save_unique(
        &dir,
        &format!("job_{}", timestamp_name()),
        rgba,
        w,
        h,
        &Config::default(),
    )
    .map_err(|e| e.to_string())?;
    let path: Vec<_> = tmp.as_os_str().encode_wide().chain([0]).collect();
    let verb: Vec<_> = "print".encode_utf16().chain([0]).collect();
    let status = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            path.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    } as isize;
    if status <= 32 {
        let _ = std::fs::remove_file(tmp);
        return Err(format!("ShellExecuteW: {status}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_second_does_not_replace() {
        let dir = std::env::temp_dir().join(format!("prtsc-save-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let cfg = Config::default();
        let p = save_unique(&dir, "shot", &[1, 2, 3, 255], 1, 1, &cfg).unwrap();
        let q = save_unique(&dir, "shot", &[5, 6, 7, 255], 1, 1, &cfg).unwrap();
        assert_ne!(p, q);
        assert_eq!(image::open(p).unwrap().to_rgba8().as_raw(), &[1, 2, 3, 255]);
        assert_eq!(image::open(q).unwrap().to_rgba8().as_raw(), &[5, 6, 7, 255]);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn named_exports_do_not_clobber_or_change_defaults() {
        let dir = std::env::temp_dir().join(format!("prtsc-export-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let cfg = Config::default();
        for (ext, fmt) in [
            ("png", image::ImageFormat::Png),
            ("jpg", image::ImageFormat::Jpeg),
            ("bmp", image::ImageFormat::Bmp),
        ] {
            let path = dir.join(format!("Пример 1.{ext}"));
            let save = |replace, pixels: &[u8]| save_named(&path, replace, pixels, 1, 1, &cfg);
            let read = || std::fs::read(&path).unwrap();
            let before = b"keep";
            std::fs::write(&path, before).unwrap();
            assert_eq!(
                save(false, &[23; 4]).unwrap_err().kind(),
                io::ErrorKind::AlreadyExists
            );
            assert!(save(true, &[]).is_err());
            assert_eq!(read(), before);
            save(true, &[11; 4]).unwrap();
            assert_eq!(image::guess_format(&read()).unwrap(), fmt);
            std::fs::remove_file(&path).unwrap();
            save(false, &[77; 4]).unwrap();
            assert_eq!(image::guess_format(&read()).unwrap(), fmt);
            assert_eq!(cfg.formats.format, "png");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn valid_formats() {
        let mut c = Config::default();
        for fmt in ["png", "bmp", "jpeg"] {
            c.formats.format = fmt.into();
            let mut b = vec![];
            encode(&mut b, &[33; 48], 3, 4, &c).unwrap();
            let im = image::load_from_memory(&b).unwrap();
            assert_eq!((im.width(), im.height()), (3, 4));
        }
    }
    #[test]
    fn truncated_input_is_error() {
        assert!(encode(Vec::new(), &[1; 5], 3, 3, &Config::default()).is_err());
    }
    #[test]
    fn epoch_and_leap() {
        assert_eq!(days_to_ymd(0), (1970, 1, 1));
        assert_eq!(days_to_ymd(11016), (2000, 2, 29));
    }
}
