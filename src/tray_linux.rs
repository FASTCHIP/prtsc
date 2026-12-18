//! X11 passive grabs and XEmbed tray icon.
use super::*;
use crate::i18n::Locale;
use std::time::{Duration, Instant};
use x11rb::{
    connection::Connection,
    image::Image,
    protocol::{xproto::*, Event},
    rust_connection::RustConnection as Conn,
    wrapper::ConnectionExt as _,
};
type ResultX<T> = Result<T, Box<dyn std::error::Error>>;
fn atom(c: &Conn, s: &str) -> ResultX<u32> {
    Ok(c.intern_atom(false, s.as_bytes())?.reply()?.atom)
}
fn xkey(k: u32) -> u32 {
    match k {
        0x2c => 0xff61,
        32 => 32,
        33 => 0xff55,
        34 => 0xff56,
        35 => 0xff57,
        36 => 0xff50,
        37 => 0xff51,
        38 => 0xff52,
        39 => 0xff53,
        40 => 0xff54,
        45 => 0xff63,
        46 => 0xffff,
        65..=90 => k + 32,
        112..=135 => 0xffbe + k - 112,
        _ => k,
    }
}
pub fn unavailable(hk: &Hotkeys) -> Vec<String> {
    let Some(value) = std::env::var_os("PRTSC_HOTKEY_STATUS") else {
        return Vec::new();
    };
    let Ok(mask) = value.to_string_lossy().parse::<u8>() else {
        return Vec::new();
    };
    entries(hk)
        .into_iter()
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
        .map(|(_, (s, _))| s.to_owned())
        .collect()
}
fn grab_failures(h: &Hotkeys, keys: &[(u8, u16, usize)]) -> u8 {
    let mut mask = 0;
    for (i, (_, on)) in entries(h).into_iter().enumerate() {
        if on && keys.iter().filter(|(_, _, j)| *j == i).count() < 4 {
            mask |= 1 << i;
        }
    }
    mask
}
fn grabs(c: &Conn, root: u32, cfg: &Config) -> ResultX<Vec<(u8, u16, usize)>> {
    c.ungrab_key(0, root, ModMask::ANY)?.check()?;
    let setup = c.setup();
    let first = setup.min_keycode;
    let keys = c
        .get_keyboard_mapping(first, setup.max_keycode - first + 1)?
        .reply()?;
    let mut list = vec![];
    for (i, (s, on)) in entries(&cfg.hotkeys).into_iter().enumerate() {
        if !on {
            continue;
        }
        let Some((m, k)) = parse_hotkey(s) else {
            eprintln!("Invalid shortcut: {s}");
            continue;
        };
        let Some(offset) = keys
            .keysyms
            .chunks(keys.keysyms_per_keycode as usize)
            .position(|row| row[0] == xkey(k))
        else {
            eprintln!("Unmapped: {s}");
            continue;
        };
        let code = first + offset as u8;
        let mask = ((m & 1) * 8 + (m & 2) * 2 + (m & 4) / 4 + (m & 8) * 8) as u16;
        let mut reported = false;
        for locks in [0u16, 2, 16, 18] {
            let state = mask | locks;
            match c
                .grab_key(
                    false,
                    root,
                    state.into(),
                    code,
                    GrabMode::ASYNC,
                    GrabMode::ASYNC,
                )?
                .check()
            {
                Ok(()) => list.push((code, state, i)),
                Err(e) if !reported => {
                    eprintln!("{}: {e}", label(s));
                    reported = true;
                }
                Err(_) => {}
            }
        }
    }
    Ok(list)
}
fn paint(c: &Conn, screen: &Screen, win: u32, gc: u32) -> ResultX<()> {
    let geom = c.get_geometry(win)?.reply()?;
    let size = geom.width.min(geom.height).clamp(1, 128);
    let png = image::load_from_memory(include_bytes!("../assets/app_icon.png"))?
        .thumbnail_exact(size.into(), size.into())
        .into_rgba8();
    let mut image = Image::allocate_native(size, size, screen.root_depth, c.setup())?;
    for (x, y, p) in png.enumerate_pixels() {
        let rgb = |v: u8| (v as u32 * p[3] as u32 + 35 * (255 - p[3] as u32)) / 255;
        image.put_pixel(
            x as u16,
            y as u16,
            rgb(p[0]) << 16 | rgb(p[1]) << 8 | rgb(p[2]),
        );
    }
    image.put(
        c,
        win,
        gc,
        ((geom.width - size) / 2) as i16,
        ((geom.height - size) / 2) as i16,
    )?;
    c.flush()?;
    Ok(())
}
fn main_loop(mut cfg: Config, locale: Locale) -> ResultX<()> {
    let (c, index) = x11rb::connect(None)?;
    let sc = &c.setup().roots[index];
    let root = sc.root;
    let win = c.generate_id()?;
    let gc = c.generate_id()?;
    c.create_window(
        sc.root_depth,
        win,
        root,
        0,
        0,
        24,
        24,
        0,
        WindowClass::INPUT_OUTPUT,
        sc.root_visual,
        &CreateWindowAux::new()
            .background_pixel(sc.black_pixel)
            .event_mask(
                // Select presses too: otherwise the embedding GTK socket can own the grab.
                EventMask::EXPOSURE
                    | EventMask::BUTTON_PRESS
                    | EventMask::BUTTON_RELEASE
                    | EventMask::STRUCTURE_NOTIFY,
            ),
    )?
    .check()?;
    c.create_gc(gc, win, &CreateGCAux::new())?.check()?;
    // GtkSocket in mate-panel otherwise collapses the XEmbed client to a single pixel.
    let mut hints = x11rb::properties::WmSizeHints::new();
    hints.min_size = Some((24, 24));
    hints.base_size = Some((24, 24));
    hints.set_normal_hints(&c, win)?.check()?;
    let info = atom(&c, "_XEMBED_INFO")?;
    c.change_property32(PropMode::REPLACE, win, info, info, &[0, 1])?;
    c.change_property8(
        PropMode::REPLACE,
        win,
        AtomEnum::WM_NAME,
        AtomEnum::STRING,
        b"prtsc",
    )?;
    let sel = atom(&c, &format!("_NET_SYSTEM_TRAY_S{index}"))?;
    let opcode = atom(&c, "_NET_SYSTEM_TRAY_OPCODE")?;
    let mut owner = 0;
    let mut keys = grabs(&c, root, &cfg)?;
    let mut children = Children {
        failure_mask: grab_failures(&cfg.hotkeys, &keys),
        ..Default::default()
    };
    let mut modified = fs::metadata(Config::path()).and_then(|m| m.modified()).ok();
    let mut check = Instant::now();
    let mut menu: Option<Child> = None;
    let mut last_mask = 0;
    loop {
        if Instant::now() >= check {
            check = Instant::now() + Duration::from_millis(750);
            children.reap();
            if let Some(new) = reload(&mut modified) {
                if cfg.hotkeys != new.hotkeys {
                    keys = grabs(&c, root, &new)?;
                    children.failure_mask = grab_failures(&new.hotkeys, &keys);
                }
                cfg = new;
            }
            if children.failure_mask != last_mask {
                if children.failure_mask != 0 {
                    let l =
                        Locale::load(&cfg.effective_language()).unwrap_or_else(|| locale.clone());
                    crate::desktop::notify(&cfg, &l, crate::desktop::Notice::ShortcutBusy);
                }
                last_mask = children.failure_mask;
            }
            let new = c.get_selection_owner(sel)?.reply()?.owner;
            if new != 0 && new != owner {
                c.send_event(
                    false,
                    new,
                    EventMask::NO_EVENT,
                    ClientMessageEvent::new(32, new, opcode, [0, 0, win, 0, 0]),
                )?
                .check()?;
                c.flush()?;
            }
            owner = new;
        }
        if let Some(m) = &mut menu {
            if m.try_wait()?.is_some() {
                let res = menu.take().unwrap().wait_with_output()?;
                if res.status.success() {
                    match String::from_utf8_lossy(&res.stdout).trim() {
                        "1" => children.launch(0)?,
                        "2" => children.launch(3)?,
                        "3" => return Ok(()),
                        "4" => children.launch(4)?,
                        "5" => children.launch(5)?,
                        _ => {}
                    }
                }
            }
        }
        match c.poll_for_event()? {
            Some(Event::KeyPress(e)) => {
                let state = u16::from(e.state) & 255;
                if let Some(&(_, _, idx)) =
                    keys.iter().find(|&&(k, m, _)| e.detail == k && state == m)
                {
                    if record_lock().is_ok() {
                        children.launch(idx)?;
                    }
                }
            }
            Some(Event::ButtonRelease(e)) => match e.detail {
                1 => children.launch(0)?,
                3 if menu.is_none() => {
                    let l =
                        Locale::load(&cfg.effective_language()).unwrap_or_else(|| locale.clone());
                    let res = Command::new("zenity")
                        .args([
                            "--list",
                            "--title=prtsc",
                            "--hide-header",
                            "--height=450",
                            "--width=360",
                            "--text",
                            l.tr("Выберите действие", "Choose an action"),
                            "--column=id",
                            l.tr("--column=Действие", "--column=Action"),
                            "--hide-column=1",
                            "--print-column=1",
                            "1",
                            &l.t("screenshot_app.take_screenshot"),
                            "5",
                            l.tr("Открыть папку снимков", "Open screenshot folder"),
                            "2",
                            &l.t("screenshot_app.options"),
                            "4",
                            crate::about::title(&l),
                            "3",
                            &l.t("screenshot_app.exit"),
                        ])
                        .stdout(std::process::Stdio::piped())
                        .spawn();
                    match res {
                        Ok(child) => menu = Some(child),
                        Err(_) => children.launch(3)?,
                    }
                }
                _ => {}
            },
            Some(Event::Expose(_) | Event::ConfigureNotify(_)) => paint(&c, sc, win, gc)?,
            Some(Event::MappingNotify(_)) => {
                keys = grabs(&c, root, &cfg)?;
                children.failure_mask = grab_failures(&cfg.hotkeys, &keys);
            }
            Some(Event::DestroyNotify(_)) => return Ok(()),
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(32)),
        }
    }
}
pub fn run(cfg: Config, locale: Locale) -> Result<(), String> {
    main_loop(cfg, locale).map_err(|e| e.to_string())
}
pub fn set_autostart(enabled: bool) -> io::Result<()> {
    let base = Config::config_dir();
    let path = base
        .parent()
        .ok_or_else(|| io::Error::other("XDG_CONFIG_HOME"))?
        .join("autostart/prtsc.desktop");
    if !enabled {
        return match fs::remove_file(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            r => r,
        };
    }
    let exe = std::env::current_exe()?;
    let s = exe
        .to_str()
        .filter(|s| !s.contains(['\n', '\r', '"', '`', '$', '\\']))
        .ok_or_else(|| io::Error::other("Invalid desktop path"))?
        .replace('%', "%%");
    crate::config::atomic_write(&path,format!("[Desktop Entry]\nType=Application\nName=prtsc\nExec=\"{s}\"\nIcon=prtsc\nTerminal=false\n").as_bytes())
}
