//! One resizable, scrollable settings surface. Unsaved changes never affect the desktop.
use crate::{
    config::{Config, Hotkeys, Optimize, SaveMode, Theme},
    i18n::Locale,
    tray, ui,
};
use egui::{Context, Event, Key, RichText, ViewportCommand};
use std::{io, time::Duration};
struct Recording {
    index: usize,
    _guard: std::fs::File,
}
struct OptionsApp {
    cfg: Config,
    original: Config,
    locale: Locale,
    tab: usize,
    logo: Option<egui::TextureHandle>,
    unavailable: Vec<String>,
    recording: Option<Recording>,
    error: Option<String>,
}
fn capture(ctx: &Context) -> Option<String> {
    let mut hit = ctx.input(|i| {
        i.events.iter().find_map(|e| match e {
            Event::Key {
                key,
                modifiers,
                pressed: true,
                repeat: false,
                ..
            } if !matches!(key, Key::Escape | Key::Tab | Key::Enter) => {
                Some((key.name().to_owned(), *modifiers))
            }
            _ => None,
        })
    });
    #[cfg(windows)]
    {
        // egui 0.31 has no PrintScreen key; only query this one key while recording in focus.
        if unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x2c) } < 0 {
            hit = Some(("PrtSc".to_owned(), ctx.input(|i| i.modifiers)));
        }
    }
    let (name, m) = hit.take()?;
    let mut s = String::new();
    let name = match name.as_str() {
        "ArrowUp" | "↑" => "Up",
        "ArrowDown" | "↓" => "Down",
        "ArrowLeft" | "←" => "Left",
        "ArrowRight" | "→" => "Right",
        other => other,
    };
    for (on, label) in [
        (m.ctrl, "Ctrl+"),
        (m.alt, "Alt+"),
        (m.shift, "Shift+"),
        (m.mac_cmd, "Win+"),
    ] {
        if on {
            s.push_str(label);
        }
    }
    s.push_str(name);
    Some(s)
}
fn language_label(code: &str, l: &Locale) -> String {
    match code {
        "" => l.tr("Системный", "System").into(),
        "ru" => "Русский".into(),
        "en" => "English".into(),
        _ => code.into(),
    }
}
impl OptionsApp {
    fn new(cfg: Config, locale: Locale) -> Self {
        Self {
            unavailable: tray::unavailable(&cfg.hotkeys),
            original: cfg.clone(),
            cfg,
            locale,
            tab: 0,
            logo: None,
            recording: None,
            error: None,
        }
    }
    fn save(&self) -> io::Result<()> {
        let mut rollback = None;
        let result = Config::update(|current| {
            let before = current.autostart;
            current.merge_options(&self.original, &self.cfg);
            tray::validate(&current.hotkeys).map_err(|_| io::Error::other("Invalid shortcuts"))?;
            if before != current.autostart || current.autostart {
                tray::set_autostart(current.autostart)?;
                if before != current.autostart {
                    rollback = Some(before);
                }
            }
            if !current.general.keep_selection {
                if let Err(e) = std::fs::remove_file(Config::config_dir().join("selection.toml")) {
                    if e.kind() != io::ErrorKind::NotFound {
                        return Err(e);
                    }
                }
            }
            Ok(())
        });
        if result.is_err() {
            if let Some(previous) = rollback {
                tray::set_autostart(previous)?;
            }
        }
        result
    }
    fn assign(&mut self, idx: usize, s: String) {
        let h = &mut self.cfg.hotkeys;
        match idx {
            0 => {
                h.main = s;
                h.main_enabled = true;
            }
            1 => {
                h.save_fullscreen = s;
                h.save_fullscreen_enabled = true;
            }
            _ => {
                h.copy_fullscreen = s;
                h.copy_fullscreen_enabled = true;
            }
        }
        self.recording = None;
        self.error = None;
    }
    fn general(&mut self, u: &mut egui::Ui) {
        let l = &self.locale;
        let g = &mut self.cfg.general;
        u.checkbox(
            &mut self.cfg.autostart,
            l.tr("Запускать при входе в систему", "Start at sign-in"),
        );
        u.checkbox(
            &mut g.capture_cursor,
            l.t("screenshot_app.options.capturecursor"),
        );
        u.checkbox(
            &mut g.keep_selection,
            l.tr(
                "Запоминать область после экспорта",
                "Remember selection after export",
            ),
        );
        u.checkbox(
            &mut g.auto_copy,
            l.tr(
                "При сохранении также копировать снимок",
                "Copy image when saving",
            ),
        );
        u.checkbox(
            &mut g.auto_close,
            l.tr(
                "Закрывать редактор после экспорта",
                "Close editor after export",
            ),
        );
        u.checkbox(
            &mut g.system_notifications,
            l.tr(
                "Системные уведомления о снимках",
                "Desktop notifications for screenshots",
            ),
        )
        .on_hover_text(l.tr(
            "На Windows нужен запущенный трей. Имя и путь к файлу не передаются.",
            "Requires the tray on Windows. No file names or paths are sent.",
        ));
        u.add_enabled_ui(!g.auto_close, |u| {
            u.checkbox(
                &mut g.show_bubbles,
                l.tr(
                    "Показывать результат в редакторе",
                    "Show confirmation in editor",
                ),
            );
        });
        u.add_space(4.);
        u.separator();
        u.horizontal_wrapped(|u| {
            u.label(l.t("screenshot_app.options.language"));
            egui::ComboBox::from_id_salt("language")
                .selected_text(language_label(&g.language, l))
                .show_ui(u, |u| {
                    for code in std::iter::once("").chain(Locale::available()) {
                        u.selectable_value(
                            &mut g.language,
                            code.to_string(),
                            language_label(code, l),
                        );
                    }
                });
        });
        u.horizontal_wrapped(|u| {
            u.label(l.tr("Тема", "Theme"));
            for (theme, txt) in [
                (Theme::System, l.tr("Системная", "System")),
                (Theme::Light, l.tr("Светлая", "Light")),
                (Theme::Dark, l.tr("Тёмная", "Dark")),
            ] {
                u.selectable_value(&mut g.theme, theme, txt);
            }
        });
        u.horizontal_wrapped(|u| {
            u.label(l.tr("Размер текста", "Text size"));
            u.add(
                egui::Slider::new(&mut g.text_percent, 90..=150)
                    .step_by(5.)
                    .suffix("%"),
            );
        });
    }
    fn formats(&mut self, u: &mut egui::Ui) {
        let l = &self.locale;
        u.label(l.tr("Папка для снимков", "Screenshot folder"));
        let auto = crate::actions::default_save_dir(&Config::default())
            .display()
            .to_string();
        let path = &mut self.cfg.general.last_saved_dir;
        u.add(
            egui::TextEdit::singleline(path)
                .desired_width(f32::INFINITY)
                .hint_text(auto),
        );
        u.horizontal_wrapped(|u| {
            if u.button(l.tr("Выбрать папку…", "Browse…")).clicked() {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    *path = dir.display().to_string();
                }
            }
            if u.button(l.tr("По умолчанию", "Default folder")).clicked() {
                path.clear();
            }
        });
        u.horizontal_wrapped(|u| {
            u.label(l.tr("Способ сохранения", "Save behaviour"));
            for (mode, txt) in [
                (
                    SaveMode::Folder,
                    l.tr("Сразу в папку снимков", "Straight to the folder"),
                ),
                (
                    SaveMode::Ask,
                    l.tr("Спрашивать имя и папку", "Ask for a name and folder"),
                ),
            ] {
                u.selectable_value(&mut self.cfg.general.save_mode, mode, txt);
            }
        });
        u.add_space(6.);
        u.separator();
        let f = &mut self.cfg.formats;
        u.horizontal_wrapped(|u| {
            u.label(l.tr("Формат файла", "File format"));
            for fmt in ["png", "jpeg", "bmp"] {
                u.selectable_value(&mut f.format, fmt.into(), fmt.to_uppercase());
            }
        });
        match f.format.as_str() {
            "jpeg" => {
                u.label(l.t("screenshot_app.options.jpegquality"));
                u.add(egui::Slider::new(&mut f.jpeg_quality, 1..=100));
            }
            "png" => {
                let mut checked = self.cfg.optimize != Optimize::Never;
                if u.checkbox(
                    &mut checked,
                    l.tr(
                        "Сильнее сжимать PNG без потери качества",
                        "Use stronger lossless PNG compression",
                    ),
                )
                .changed()
                {
                    self.cfg.optimize = if checked {
                        Optimize::OnSave
                    } else {
                        Optimize::Never
                    };
                }
            }
            _ => {}
        }
    }
    fn shortcuts(&mut self, u: &mut egui::Ui) {
        let l = &self.locale;
        let h = &mut self.cfg.hotkeys;
        let mut start = None;
        for (i, (caption, key, on)) in [
            (
                l.tr("Выделить область", "Select area"),
                &mut h.main,
                &mut h.main_enabled,
            ),
            (
                l.tr("Сохранить весь экран", "Save full screen"),
                &mut h.save_fullscreen,
                &mut h.save_fullscreen_enabled,
            ),
            (
                l.tr("Копировать весь экран", "Copy full screen"),
                &mut h.copy_fullscreen,
                &mut h.copy_fullscreen_enabled,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            u.push_id(i, |u| {
                u.horizontal_wrapped(|u| {
                    let w = u.available_width();
                    let width = (w - 179.).max(140.);
                    u.allocate_ui_with_layout(
                        egui::vec2(width, 34.),
                        egui::Layout::top_down(egui::Align::Min),
                        |u| {
                            u.set_width(width);
                            u.set_min_height(34.);
                            u.checkbox(on, caption);
                        },
                    );
                    let label = if self.recording.as_ref().is_some_and(|r| r.index == i) {
                        l.tr("Нажмите…", "Press keys…").to_owned()
                    } else {
                        tray::label(key)
                    };
                    if u.add_sized([155., 34.], egui::Button::new(label)).clicked() {
                        start = Some(i);
                    }
                });
            });
            u.separator();
        }
        let conflicts = tray::entries(h)
            .into_iter()
            .filter(|(s, on)| {
                *on && self
                    .unavailable
                    .iter()
                    .any(|e| tray::parse_hotkey(e) == tray::parse_hotkey(s))
            })
            .map(|(s, _)| tray::label(s))
            .collect::<Vec<_>>();
        if !conflicts.is_empty() {
            u.label(
                RichText::new(format!(
                    "{}: {}. {}",
                    l.tr("Занято", "Unavailable"),
                    conflicts.join(", "),
                    l.tr(
                        "Освободите сочетание и сохраните настройки или выберите другое.",
                        "Free the shortcut and save, or choose another one."
                    )
                ))
                .strong(),
            );
        }
        u.label(l.tr(
            "Нажмите на сочетание и введите новое. Esc отменяет ввод.",
            "Choose a shortcut, then press the new keys. Esc cancels recording.",
        ));
        u.horizontal_wrapped(|u| {
            if u.button(l.tr("Назначить PrtSc", "Use PrtSc")).clicked() {
                *h = Hotkeys {
                    main: "PrtSc".into(),
                    main_enabled: true,
                    ..h.clone()
                };
                self.recording = None;
                self.error = None;
            }
            if u.button(l.tr("Сбросить сочетания", "Restore shortcuts"))
                .clicked()
            {
                *h = Hotkeys::default();
                self.recording = None;
                self.error = None;
            }
        });
        if let Some(index) = start {
            self.recording = None;
            match tray::record_lock() {
                Ok(f) => {
                    self.recording = Some(Recording { index, _guard: f });
                    self.error = None;
                }
                Err(e) => self.error = Some(self.locale.error_text(&e.to_string())),
            }
        }
    }
    fn draw(&mut self, ctx: &Context) {
        let before = (
            self.cfg.general.theme,
            self.cfg.general.text_percent,
            self.cfg.general.language.clone(),
        );
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.recording.take().is_none() {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            return;
        }
        let was_recording = self.recording.is_some();
        if let Some(rec) = &self.recording {
            if !ctx.input(|i| i.focused) {
                self.recording = None;
            } else if let Some(s) = capture(ctx) {
                if tray::parse_hotkey(&s).is_some() {
                    self.assign(rec.index, s);
                } else {
                    self.recording = None;
                    self.error=Some(self.locale.tr("Используйте PrtSc, F-клавишу (кроме F12) или сочетание с Ctrl/Alt.","Use PrtSc, an F key except F12, or a Ctrl/Alt combination.").into());
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(16));
            }
        }
        let l = &self.locale;
        egui::TopBottomPanel::top("tabs")
            .frame(
                egui::Frame::NONE
                    .inner_margin(16)
                    .fill(ctx.style().visuals.panel_fill),
            )
            .show(ctx, |u| {
                u.horizontal_wrapped(|u| {
                    for (i, label) in [
                        l.t("screenshot_app.options.general"),
                        l.t("screenshot_app.options.formats"),
                        l.t("screenshot_app.options.hotkeys"),
                        crate::about::title(l).to_owned(),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        if u.selectable_label(self.tab == i, label).clicked() {
                            self.tab = i;
                            self.recording = None;
                            self.error = None;
                        }
                    }
                });
            });
        let err = match tray::validate(&self.cfg.hotkeys) {
            Err(true) => Some(l.tr(
                "Сочетания не должны совпадать.",
                "Choose different shortcuts.",
            )),
            Err(false) => Some(l.tr("Недопустимое сочетание клавиш.", "Invalid shortcut.")),
            _ => None,
        };
        let folder = &self.cfg.general.last_saved_dir;
        let path = std::path::Path::new(folder);
        let err = err.or_else(|| {
            (!folder.is_empty() && (!crate::actions::acceptable_dir(path))).then_some(l.tr(
                "Укажите полный путь к локальной папке.",
                "Choose an absolute local folder path.",
            ))
        });
        let mut save = false;
        egui::TopBottomPanel::bottom("actions")
            .frame(
                egui::Frame::NONE
                    .inner_margin(16)
                    .fill(ctx.style().visuals.panel_fill),
            )
            .show(ctx, |u| {
                if let Some(msg) = err.or(self.error.as_deref()) {
                    u.colored_label(
                        if u.visuals().dark_mode {
                            egui::Color32::from_rgb(255, 157, 150)
                        } else {
                            egui::Color32::from_rgb(160, 27, 42)
                        },
                        msg,
                    );
                }
                u.horizontal_wrapped(|u| {
                    let enabled = err.is_none() && self.recording.is_none();
                    let primary = egui::Button::new(
                        RichText::new(l.tr("Сохранить", "Save")).color(egui::Color32::WHITE),
                    )
                    .fill(egui::Color32::from_rgb(0, 89, 171))
                    .min_size(egui::vec2(128., 34.));
                    save = u.add_enabled(enabled, primary).clicked()
                        || enabled
                            && !was_recording
                            && ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::S));
                    if u.add_sized([128., 34.], egui::Button::new(l.tr("Отмена", "Cancel")))
                        .clicked()
                    {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                });
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(16),
            )
            .show(ctx, |u| {
                egui::ScrollArea::vertical()
                    .id_salt(self.tab)
                    .auto_shrink([false, false])
                    .show(u, |u| match self.tab {
                        0 => self.general(u),
                        1 => self.formats(u),
                        2 => self.shortcuts(u),
                        _ => {
                            let logo = self.logo.get_or_insert_with(|| crate::about::logo(ctx));
                            crate::about::contents(u, &self.locale, logo);
                        }
                    });
            });
        if before.0 != self.cfg.general.theme || before.1 != self.cfg.general.text_percent {
            ui::theme(ctx, &self.cfg);
        }
        if before.2 != self.cfg.general.language {
            if let Some(l) =
                Locale::load(&self.cfg.effective_language()).or_else(|| Locale::load("en"))
            {
                self.locale = l;
                ctx.send_viewport_cmd(ViewportCommand::Title(title(&self.locale)));
            }
        }
        if save {
            match self.save() {
                Ok(()) => ctx.send_viewport_cmd(ViewportCommand::Close),
                Err(e) => {
                    self.error = Some(format!(
                        "{}: {e}",
                        self.locale.tr("Не удалось сохранить", "Could not save")
                    ))
                }
            }
        }
    }
}
impl eframe::App for OptionsApp {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.draw(ctx);
    }
}
fn title(l: &Locale) -> String {
    format!("prtsc — {}", l.t("screenshot_app.options"))
}
pub fn run(cfg: Config, l: Locale) -> Result<(), String> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(ui::icon())
            .with_inner_size([570., 520.])
            .with_min_inner_size([390., 330.]),
        ..Default::default()
    };
    eframe::run_native(
        &title(&l),
        opts,
        Box::new(move |cc| {
            ui::install(&cc.egui_ctx, &cfg);
            Ok(Box::new(OptionsApp::new(cfg, l)))
        }),
    )
    .map_err(|e| e.to_string())
}
