//! Save a named export without changing the quick-save defaults.
use crate::{actions, config::Config, i18n::Locale};
use egui::{self, Key, ViewportCommand};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq)]
struct Stamp {
    path: PathBuf,
    length: u64,
    modified: std::time::SystemTime,
}

pub struct Dialog {
    folder: String,
    name: String,
    ext: &'static str,
    confirm: Option<Stamp>,
    error: Option<String>,
    focus: bool,
    browse: bool,
}

pub enum Response {
    Pending,
    Cancel,
    Write(PathBuf, bool),
}

fn file_name(input: &str, ext: &str) -> Option<String> {
    let s = input.trim();
    let base = s.split('.').next()?.trim().to_ascii_uppercase();
    if s.is_empty()
        || s.ends_with('.')
        || s.starts_with('.')
        || s.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || s.chars().any(char::is_control)
        || matches!(
            base.as_str(),
            "CON" | "NUL" | "AUX" | "PRN" | "CONIN$" | "CONOUT$"
        )
        || ["COM", "LPT"].into_iter().any(|prefix| {
            base.strip_prefix(prefix)
                .is_some_and(|tail| tail.len() == 1 && tail.as_bytes()[0].is_ascii_digit())
        })
    {
        return None;
    }
    let stem = s
        .rsplit_once('.')
        .filter(|(_, suffix)| {
            matches!(
                suffix.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "png" | "bmp"
            )
        })
        .map_or(s, |(stem, _)| stem);
    Some(format!("{stem}.{ext}"))
}

impl Dialog {
    pub fn new(folder: &Path, cfg: &Config) -> Self {
        Self {
            folder: folder.to_string_lossy().into_owned(),
            name: actions::timestamp_name(),
            ext: actions::extension(cfg),
            confirm: None,
            error: None,
            focus: true,
            browse: false,
        }
    }
    pub fn failed(&mut self, msg: String) {
        self.error = Some(msg);
        self.confirm = None;
    }
    fn prepare(&mut self, path: PathBuf, l: &Locale) -> io::Result<Response> {
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Response::Write(path, false)),
            Err(e) => Err(e),
            Ok(m) if m.is_file() => {
                let stamp = Stamp {
                    path: path.clone(),
                    length: m.len(),
                    modified: m.modified()?,
                };
                if self.confirm.as_ref() == Some(&stamp) {
                    return Ok(Response::Write(path, true));
                }
                self.confirm = Some(stamp);
                self.error = None;
                Ok(Response::Pending)
            }
            Ok(_) => Err(io::Error::other(l.tr(
                "Выберите другое имя: путь занят папкой или ссылкой.",
                "Choose another name: this path is a folder or link.",
            ))),
        }
    }
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        frame: Option<&eframe::Frame>,
        screen: egui::Rect,
        l: &Locale,
    ) -> Response {
        // Lower the topmost overlay for one frame before opening the native picker.
        if self.browse {
            self.browse = false;
            if let Some(frame) = frame {
                let mut picker = rfd::FileDialog::new()
                    .set_parent(frame)
                    .set_title(l.tr("Выберите папку", "Choose a folder"));
                let dir = Path::new(&self.folder);
                if actions::acceptable_dir(dir) && dir.is_dir() {
                    picker = picker.set_directory(dir);
                }
                if let Some(chosen) = picker.pick_folder() {
                    self.folder = chosen.to_string_lossy().into_owned();
                    self.confirm = None;
                    self.error = None;
                }
            }
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            ctx.request_repaint();
            return Response::Pending;
        }
        let id = egui::Id::new("save-as");
        let offset = screen.center() - ctx.screen_rect().center();
        let area = egui::Modal::default_area(id).anchor(egui::Align2::CENTER_CENTER, offset);
        let modal = egui::Modal::new(id)
            .area(area)
            .frame(
                egui::Frame::popup(&ctx.style())
                    .inner_margin(18)
                    .corner_radius(12),
            )
            .show(ctx, |u| {
                u.set_width((screen.width() - 66.).clamp(170., 465.));
                u.heading(l.tr("Сохранить как…", "Save as…"));
                egui::ScrollArea::vertical()
                    .max_height((screen.height() - 140.).max(95.))
                    .show(u, |u| {
                        u.label(l.tr("Имя файла", "File name"));
                        let mut name = egui::TextEdit::singleline(&mut self.name)
                            .id(id.with("name"))
                            .desired_width(f32::INFINITY)
                            .char_limit(240)
                            .show(u);
                        if self.focus {
                            self.focus = false;
                            name.response.request_focus();
                            let all = egui::text::CCursorRange::two(
                                egui::text::CCursor::new(0),
                                egui::text::CCursor::new(self.name.chars().count()),
                            );
                            name.state.cursor.set_char_range(Some(all));
                            name.state.store(ctx, name.response.id);
                        }
                        let mut changed = name.response.changed();
                        u.horizontal_wrapped(|u| {
                            for (value, label) in [("png", "PNG"), ("jpg", "JPEG"), ("bmp", "BMP")]
                            {
                                changed |=
                                    u.selectable_value(&mut self.ext, value, label).changed();
                            }
                        });
                        u.label(l.tr("Папка", "Folder"));
                        u.horizontal(|u| {
                            changed |= u
                                .add(
                                    egui::TextEdit::singleline(&mut self.folder)
                                        .desired_width((u.available_width() - 50.).max(70.)),
                                )
                                .changed();
                            if u.button(" … ")
                                .on_hover_text(l.tr("Выбрать папку…", "Choose folder…"))
                                .clicked()
                            {
                                self.browse = true;
                                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(
                                    egui::WindowLevel::Normal,
                                ));
                                ctx.request_repaint();
                            }
                        });
                        if changed {
                            self.confirm = None;
                            self.error = None;
                        }
                        if let Some(err) = &self.error {
                            u.colored_label(u.visuals().error_fg_color, err);
                        } else if self.confirm.is_some() {
                            u.strong(l.tr(
                                "Файл уже существует. Заменить его?",
                                "File already exists. Replace it?",
                            ));
                        } else if let Some(f) = file_name(&self.name, self.ext) {
                            u.label(egui::RichText::new(f).small());
                        }
                    });
                u.separator();
                u.horizontal_wrapped(|u| {
                    let title = if self.confirm.is_some() {
                        l.tr("Заменить", "Replace")
                    } else {
                        l.tr("Сохранить", "Save")
                    };
                    let submit = u
                        .add_sized(
                            [112., 34.],
                            egui::Button::new(
                                egui::RichText::new(title).color(egui::Color32::WHITE),
                            )
                            .fill(egui::Color32::from_rgb(0, 89, 171)),
                        )
                        .clicked();
                    let cancel = u
                        .add_sized([100., 34.], egui::Button::new(l.tr("Отмена", "Cancel")))
                        .clicked();
                    (submit, cancel)
                })
                .inner
            });
        if modal.inner.1 || modal.should_close() {
            return Response::Cancel;
        }
        let enter = ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key {
                        key: Key::Enter,
                        pressed: true,
                        repeat: false,
                        ..
                    }
                )
            })
        });
        if self.browse || !(modal.inner.0 || (enter && self.confirm.is_none())) {
            return Response::Pending;
        }
        let Some(name) = file_name(&self.name, self.ext) else {
            self.failed(
                l.tr(
                    "Введите допустимое имя без пути.",
                    "Enter a valid file name without a path.",
                )
                .into(),
            );
            return Response::Pending;
        };
        let dir = PathBuf::from(&self.folder);
        if !actions::acceptable_dir(&dir) {
            self.failed(
                l.tr(
                    "Нужен полный путь к локальной папке.",
                    "Choose an absolute local folder path.",
                )
                .into(),
            );
            return Response::Pending;
        }
        match self.prepare(dir.join(name), l) {
            Ok(Response::Pending) => {
                ctx.request_repaint();
                Response::Pending
            }
            Ok(other) => other,
            Err(e) => {
                self.failed(l.error_text(&e.to_string()));
                Response::Pending
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_basename_only() {
        for bad in [
            "", "..", "../test", "x\\y", "LPT1.jpg", "con", "x:", "T\nX", "file.", ".hidden",
        ] {
            assert_eq!(file_name(bad, "jpg"), None);
        }
        assert_eq!(
            file_name("Кадр 1.BMP", "jpg").as_deref(),
            Some("Кадр 1.jpg")
        );
        assert_eq!(file_name("v1.2", "png").as_deref(), Some("v1.2.png"));
    }
    #[test]
    fn overwrite_requires_confirmation_for_the_current_file() {
        let dir = std::env::temp_dir().join(format!("prtsc-confirm-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("example.png");
        let l = Locale::load("ru").unwrap();
        let mut d = Dialog::new(&dir, &Config::default());
        assert!(matches!(
            d.prepare(path.clone(), &l).unwrap(),
            Response::Write(_, false)
        ));
        fs::write(&path, b"old").unwrap();
        assert!(matches!(
            d.prepare(path.clone(), &l).unwrap(),
            Response::Pending
        ));
        fs::write(&path, b"changed").unwrap();
        assert!(matches!(
            d.prepare(path.clone(), &l).unwrap(),
            Response::Pending
        ));
        assert!(matches!(
            d.prepare(path.clone(), &l).unwrap(),
            Response::Write(_, true)
        ));
        assert_eq!(fs::read(path).unwrap(), b"changed");
        fs::remove_dir_all(dir).unwrap();
    }
}
