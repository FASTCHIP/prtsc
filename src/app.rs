//! Frozen desktop and one ordered annotation history for both display and export.
use crate::{
    actions,
    capture::{Capture, Monitor},
    config::Config,
    editor::{self, Ann},
    i18n::Locale,
    ui::{self, Bar, Cmd, Tool, ACCENT, BUTTONS, GLYPH, PANEL},
};
use egui::{
    pos2, vec2, Color32, ColorImage, Context, CursorIcon, Event, Key, Pos2, Rect, Stroke,
    StrokeKind, TextureHandle, TextureOptions, ViewportCommand,
};
use std::path::PathBuf;
#[derive(Clone, Copy)]
enum Drag {
    New(Pos2),
    Move(Pos2, Rect),
    Handle(usize, Rect),
    Draw,
}
struct Tiles(Vec<(TextureHandle, Rect)>);
impl Tiles {
    fn new(ctx: &Context, rgba: &[u8], w: usize, h: usize) -> Self {
        let mut tiles = Vec::new();
        let size = ctx.input(|i| i.max_texture_side).clamp(1, 1024);
        for y in (0..h).step_by(size) {
            for x in (0..w).step_by(size) {
                let tw = (w - x).min(size);
                let th = (h - y).min(size);
                let mut pixels = Vec::with_capacity(tw * th);
                for row in y..y + th {
                    let a = (row * w + x) * 4;
                    pixels.extend(
                        rgba[a..a + tw * 4]
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|p| Color32::from_rgb(p[0], p[1], p[2])),
                    );
                }
                let image = ColorImage {
                    size: [tw, th],
                    pixels,
                };
                tiles.push((
                    ctx.load_texture("capture", image, TextureOptions::NEAREST),
                    Rect::from_min_size(pos2(x as f32, y as f32), vec2(tw as f32, th as f32)),
                ));
            }
        }
        Self(tiles)
    }
    fn paint(&self, p: &egui::Painter, origin: Pos2, scale: f32) {
        for (tex, r) in &self.0 {
            p.image(
                tex.id(),
                Rect::from_min_size(origin + r.min.to_vec2() / scale, r.size() / scale),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        }
    }
}
struct FrameImage {
    pixels: Vec<u8>,
    tiles: Tiles,
    area: Monitor,
}
pub struct App {
    cap: Capture,
    scale: f32,
    background: Vec<(Monitor, Tiles)>,
    sel: Option<Rect>,
    drag: Option<Drag>,
    cfg: Config,
    locale: Locale,
    status: Option<String>,
    tool: Tool,
    color: [u8; 4],
    anns: Vec<Ann>,
    drawing: Option<Ann>,
    image: Option<FrameImage>,
    text_buf: String,
    show_color: bool,
    sized: bool,
    focus_text: bool,
    previous: Option<Rect>,
}
const PRESET_COLORS: [[u8; 4]; 8] = [
    [255, 255, 255, 255],
    [255, 64, 64, 255],
    [255, 160, 32, 255],
    [255, 230, 0, 255],
    [64, 200, 90, 255],
    [64, 140, 255, 255],
    [170, 90, 220, 255],
    [20, 20, 20, 255],
];

fn selection_file() -> PathBuf {
    Config::config_dir().join("selection.toml")
}
pub fn previous(cfg: &Config) -> Option<Monitor> {
    if !cfg.general.keep_selection {
        return None;
    }
    let path = selection_file();
    let path = if path.is_file() {
        path
    } else {
        Config::read_dir_path().ok()?.join("selection.toml")
    };
    toml::from_str(&std::fs::read_to_string(path).ok()?).ok()
}
fn local(m: Monitor, b: Monitor, scale: f32) -> Rect {
    Rect::from_min_size(
        pos2((m.left - b.left) as f32, (m.top - b.top) as f32) / scale,
        vec2(m.width as f32, m.height as f32) / scale,
    )
}
fn physical(sel: Rect, virt: Monitor, k: f32) -> Option<Monitor> {
    let r = sel.intersect(local(virt, virt, k));
    if !r.is_positive() {
        return None;
    }
    let min = (r.min.to_vec2() * k).round();
    let max = (r.max.to_vec2() * k).round();
    let area = Monitor {
        left: virt.left + min.x as i32,
        top: virt.top + min.y as i32,
        width: (max.x - min.x) as u32,
        height: (max.y - min.y) as u32,
    };
    area.fits(virt).then_some(area)
}
fn chip(
    p: &egui::Painter,
    bounds: Rect,
    center: Pos2,
    text: String,
    size: f32,
    avoid: Option<Rect>,
) {
    let g = p.layout(
        text,
        egui::FontId::proportional(size),
        GLYPH,
        (bounds.width() - 32.).max(20.),
    );
    let mut r = Rect::from_center_size(center, g.size() + vec2(20., 10.));
    let place = |rect: Rect| {
        let a = bounds.min + vec2(4., 4.);
        let b = (bounds.max - rect.size() - vec2(4., 4.)).max(a);
        Rect::from_min_size(rect.min.clamp(a, b), rect.size())
    };
    r = place(r);
    if let Some(bar) = avoid.filter(|b| b.intersects(r)) {
        r = place(Rect::from_min_size(
            pos2(
                r.min.x,
                if bar.top() > bounds.top() + r.height() + 10. {
                    bar.top() - r.height() - 6.
                } else {
                    bar.bottom() + 6.
                },
            ),
            r.size(),
        ));
    }
    p.rect_filled(r, 7, PANEL);
    p.galley(r.min + vec2(10., 5.), g, GLYPH);
}
impl App {
    pub fn new(
        ctx: &Context,
        cap: Capture,
        cfg: Config,
        locale: Locale,
        demo: Option<Monitor>,
    ) -> Self {
        ui::install(ctx, &cfg);
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let scale = ctx.pixels_per_point().max(0.5);
        let sel = demo
            .filter(|m| m.fits(cap.virt))
            .map(|d| local(d, cap.virt, scale));
        let background = cap
            .monitors
            .iter()
            .map(|m| {
                (
                    m.monitor,
                    Tiles::new(
                        ctx,
                        &m.rgba,
                        m.monitor.width as usize,
                        m.monitor.height as usize,
                    ),
                )
            })
            .collect();
        Self {
            cap,
            scale,
            background,
            sel,
            drag: None,
            cfg,
            locale,
            status: None,
            tool: Tool::Pen,
            color: PRESET_COLORS[5],
            anns: Vec::new(),
            drawing: None,
            image: None,
            text_buf: String::new(),
            show_color: false,
            sized: false,
            focus_text: false,
            previous: None,
        }
    }
    fn area(&self) -> Option<Monitor> {
        physical(self.sel?, self.cap.virt, self.scale)
    }
    fn bounds(&self) -> Rect {
        local(self.cap.virt, self.cap.virt, self.scale)
    }
    fn display(&self) -> Rect {
        let sel = self.sel.unwrap_or_else(|| self.bounds());
        self.background
            .iter()
            .map(|(m, _)| local(*m, self.cap.virt, self.scale))
            .max_by_key(|r| r.intersect(sel).area().max(0.) as u64)
            .unwrap_or_else(|| self.bounds())
    }
    fn refresh(&mut self, ctx: &Context) {
        self.image = None;
        if let Some(m) = self.area().filter(|_| !self.anns.is_empty()) {
            let pixels = editor::rasterize(&self.cap.crop(m), m.width, m.height, &self.anns);
            let tiles = Tiles::new(ctx, &pixels, m.width as usize, m.height as usize);
            self.image = Some(FrameImage {
                area: m,
                pixels,
                tiles,
            });
        }
    }
    fn apply(&mut self, cmd: Cmd, ctx: &Context) {
        match cmd {
            Cmd::Use(t) => {
                self.tool = t;
                self.focus_text = t == Tool::Text;
                self.show_color = false;
            }
            Cmd::Color => self.show_color = !self.show_color,
            Cmd::Undo => {
                if self.anns.pop().is_some() {
                    self.refresh(ctx);
                }
            }
            Cmd::Close => ctx.send_viewport_cmd(ViewportCommand::Close),
            _ => {
                let Some(m) = self.area() else {
                    return;
                };
                let raw;
                let pixels = if let Some(im) = self.image.as_ref().filter(|im| im.area == m) {
                    &im.pixels
                } else {
                    raw = editor::rasterize(&self.cap.crop(m), m.width, m.height, &self.anns);
                    &raw
                };
                let l = &self.locale;
                let copy = || actions::copy_to_clipboard(pixels, m.width, m.height);
                let result = match cmd {
                    Cmd::Save => actions::save_crop(pixels, m.width, m.height, &self.cfg)
                        .map_err(|e| e.to_string())
                        .and_then(|path| {
                            if self.cfg.general.auto_copy {
                                copy().map_err(|e| {
                                    format!(
                                        "{} {}. {}: {e}",
                                        l.tr("Сохранено:", "Saved:"),
                                        path.display(),
                                        l.tr("Буфер обмена", "Clipboard")
                                    )
                                })?;
                            }
                            Ok(format!(
                                "{} {}",
                                l.tr("Сохранено:", "Saved:"),
                                path.display()
                            ))
                        }),
                    Cmd::Copy => copy().map(|_| {
                        l.tr("Скопировано в буфер обмена", "Copied to clipboard")
                            .to_owned()
                    }),
                    Cmd::Print => actions::print_image(pixels, m.width, m.height)
                        .map(|_| l.tr("Отправлено на печать", "Sent to print").to_owned()),
                    _ => unreachable!(),
                };
                match result {
                    Ok(note) => {
                        if self.cfg.general.keep_selection {
                            if let Err(e) = toml::to_string(&m)
                                .map_err(std::io::Error::other)
                                .and_then(|s| {
                                    crate::config::atomic_write(&selection_file(), s.as_bytes())
                                })
                            {
                                self.status = Some(format!("{note} · {e}"));
                                return;
                            }
                        }
                        self.status = self.cfg.general.show_bubbles.then_some(note);
                        if self.cfg.general.auto_close {
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                    }
                    Err(e) => self.status = Some(format!("{}: {e}", l.tr("Ошибка", "Error"))),
                }
            }
        }
        ctx.request_repaint();
    }
    fn press(&mut self, p: Pos2) {
        let p = self.bounds().clamp(p);
        self.status = None;
        if let Some(r) = self.sel {
            if let Some(i) = handle_at(r, p) {
                self.drag = Some(Drag::Handle(i, r));
                return;
            }
            if r.contains(p) {
                if self.tool == Tool::Move {
                    self.drag = Some(Drag::Move(p, r));
                    return;
                }
                let a = self.point(p, r);
                let color = self.color;
                let width = 3;
                self.drawing = Some(match self.tool {
                    Tool::Pen => Ann::Pen {
                        pts: vec![a],
                        color,
                        width,
                    },
                    Tool::Marker => Ann::Marker {
                        pts: vec![a],
                        color,
                        width: 13,
                    },
                    Tool::Rect => Ann::Rect {
                        a,
                        b: a,
                        color,
                        width,
                    },
                    Tool::Line => Ann::Line {
                        a,
                        b: a,
                        color,
                        width,
                    },
                    Tool::Arrow => Ann::Arrow {
                        a,
                        b: a,
                        color,
                        width,
                    },
                    Tool::Circle => Ann::Circle {
                        a,
                        b: a,
                        color,
                        width,
                    },
                    Tool::Blur => Ann::Blur { a, b: a },
                    Tool::Text => {
                        if self.text_buf.trim().is_empty() {
                            self.focus_text = true;
                            return;
                        }
                        if editor::font_path().is_none() {
                            self.status =
                                Some(self.locale.tr("Не найден шрифт", "Missing font").into());
                            return;
                        }
                        Ann::Text {
                            pos: a,
                            text: self.text_buf.clone(),
                            size: 20,
                            color,
                        }
                    }
                    Tool::Move => unreachable!(),
                });
                self.drag = Some(Drag::Draw);
                return;
            }
        }
        self.previous = self.sel;
        self.sel = Some(Rect::from_two_pos(p, p));
        self.drag = Some(Drag::New(p));
    }
    fn point(&self, p: Pos2, r: Rect) -> (i32, i32) {
        let v = (r.clamp(p) - r.min) * self.scale;
        (v.x.round() as i32, v.y.round() as i32)
    }
    fn motion(&mut self, p: Pos2) {
        let bounds = self.bounds();
        let p = bounds.clamp(p);
        match self.drag {
            Some(Drag::New(a)) => self.sel = Some(Rect::from_two_pos(a, p)),
            Some(Drag::Move(a, r)) => {
                let min =
                    (r.min + (p - a)).clamp(bounds.min, (bounds.max - r.size()).max(bounds.min));
                self.sel = Some(Rect::from_min_size(min, r.size()));
            }
            Some(Drag::Handle(i, r)) => {
                let mut result = r;
                move_handle(r, i, p, &mut result);
                self.sel = Some(Rect::from_two_pos(result.min, result.max));
            }
            Some(Drag::Draw) => {
                let pos = self.point(p, self.sel.unwrap());
                match &mut self.drawing {
                    Some(Ann::Pen { pts, .. } | Ann::Marker { pts, .. }) => {
                        if pts.last() != Some(&pos) {
                            pts.push(pos);
                        }
                    }
                    Some(
                        Ann::Rect { b, .. }
                        | Ann::Line { b, .. }
                        | Ann::Arrow { b, .. }
                        | Ann::Circle { b, .. }
                        | Ann::Blur { b, .. },
                    ) => *b = pos,
                    _ => {}
                }
            }
            None => {}
        }
    }
    fn release(&mut self, p: Pos2, ctx: &Context) {
        self.motion(p);
        let Some(drag) = self.drag.take() else {
            return;
        };
        let valid = self.area().filter(|m| m.width >= 4 && m.height >= 4);
        match drag {
            Drag::Draw => {
                if let Some(a) = self.drawing.take() {
                    if !matches!(&a,Ann::Blur{a,b}|Ann::Circle{a,b,..} if a.0==b.0||a.1==b.1) {
                        self.anns.push(a);
                    }
                }
            }
            Drag::New(_) => {
                if valid.is_none() {
                    self.sel = self.previous.take();
                    return;
                }
                self.previous = None;
                self.anns.clear();
                self.show_color = false;
            }
            Drag::Handle(_, orig) => {
                let Some(m) = valid else {
                    self.sel = Some(orig);
                    return;
                };
                if let Some(old) = physical(orig, self.cap.virt, self.scale) {
                    for ann in &mut self.anns {
                        ann.translate(old.left - m.left, old.top - m.top);
                    }
                }
            }
            Drag::Move(_, _) => {}
        }
        self.sel = self.area().map(|m| local(m, self.cap.virt, self.scale));
        self.refresh(ctx);
        ctx.request_repaint();
    }
    fn bar(&mut self, ui: &mut egui::Ui, b: &Bar) -> Option<Cmd> {
        let mut clicked = None;
        ui.painter().rect_filled(b.panel, 12, PANEL);
        ui.painter().rect_stroke(
            b.panel,
            12,
            Stroke::new(1_f32, Color32::from_gray(110)),
            StrokeKind::Inside,
        );
        if b.buttons[14].top() == b.buttons[0].top() {
            for i in [1, 9, 11, 14] {
                let z = b.buttons[i].left_center() - vec2(3.5, 0.);
                ui.painter().line_segment(
                    [z - vec2(0., 10.), z + vec2(0., 10.)],
                    Stroke::new(1_f32, Color32::from_gray(108)),
                );
            }
        }
        for (r, (cmd, key, short)) in b.buttons.iter().zip(BUTTONS) {
            let mut label = if key.is_empty() {
                self.locale
                    .tr(
                        "Перемещение: стрелки · размер: Shift + стрелки",
                        "Move: arrows · resize: Shift + arrows",
                    )
                    .to_owned()
            } else {
                self.locale.t(&format!("screenshot_plugin.{key}"))
            };
            if !short.is_empty() {
                label.push_str(&format!("  ·  {short}"));
            }
            let active = cmd == Cmd::Use(self.tool) || (cmd == Cmd::Color && self.show_color);
            if ui::button(
                ui,
                *r,
                cmd,
                &label,
                active,
                Color32::from_rgb(self.color[0], self.color[1], self.color[2]),
                cmd != Cmd::Undo || !self.anns.is_empty(),
            ) {
                clicked = Some(cmd);
            }
        }
        if self.show_color {
            let size = (b.extra.width() / 8.).min(36.);
            for (i, c) in PRESET_COLORS.iter().enumerate() {
                let pos = b.extra.center() + vec2((i as f32 - 3.5) * size, 0.);
                let r = Rect::from_center_size(pos, vec2(size, 34.));
                let resp = ui.interact(r, ui.id().with(("palette", i)), egui::Sense::click());
                let label = format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label)
                });
                ui.painter()
                    .circle_filled(pos, 9., Color32::from_rgb(c[0], c[1], c[2]));
                ui.painter()
                    .circle_stroke(pos, 9., Stroke::new(1_f32, GLYPH));
                if self.color == *c || resp.hovered() || resp.has_focus() {
                    ui.painter()
                        .circle_stroke(pos, 12., Stroke::new(2_f32, ACCENT));
                }
                if resp.on_hover_text(label).clicked() {
                    self.color = *c;
                    self.show_color = false;
                }
            }
        } else if self.tool == Tool::Text {
            let edit = ui.put(
                b.extra,
                egui::TextEdit::singleline(&mut self.text_buf)
                    .id(egui::Id::new("annotation-text"))
                    .char_limit(1024)
                    .hint_text(self.locale.tr(
                        "Введите текст и щёлкните на снимке",
                        "Type text, then click the image",
                    )),
            );
            if self.focus_text {
                edit.request_focus();
                self.focus_text = false;
            }
        }
        clicked
    }
    // Arrows: move by a physical pixel. Shift adjusts the far edge. Ctrl accelerates.
    fn nudge(&mut self, ctx: &Context, key: Key, mods: egui::Modifiers) -> bool {
        let Some(mut m) = self.area() else {
            return false;
        };
        let (x, y) = match key {
            Key::ArrowLeft => (-1, 0),
            Key::ArrowRight => (1, 0),
            Key::ArrowUp => (0, -1),
            Key::ArrowDown => (0, 1),
            _ => return false,
        };
        if mods.alt || mods.mac_cmd {
            return false;
        }
        let v = self.cap.virt;
        let step = if mods.ctrl { 10 } else { 1 };
        let right = v.left + v.width as i32;
        let bottom = v.top + v.height as i32;
        if mods.shift {
            m.width = (m.width as i32 + x * step).clamp(1, right - m.left) as u32;
            m.height = (m.height as i32 + y * step).clamp(1, bottom - m.top) as u32;
        } else {
            m.left = (m.left + x * step).clamp(v.left, right - m.width as i32);
            m.top = (m.top + y * step).clamp(v.top, bottom - m.height as i32);
        }
        self.sel = Some(local(m, v, self.scale));
        self.status = None;
        self.refresh(ctx);
        ctx.request_repaint();
        true
    }
    fn key(&self, key: Key, mods: egui::Modifiers) -> Option<Cmd> {
        if mods.alt || mods.shift || mods.mac_cmd {
            return None;
        }
        if mods.ctrl || mods.command {
            return match key {
                Key::S => Some(Cmd::Save),
                Key::C => Some(Cmd::Copy),
                Key::P => Some(Cmd::Print),
                Key::Z => Some(Cmd::Undo),
                _ => None,
            };
        }
        BUTTONS
            .into_iter()
            .find(|(_, _, s)| *s == key.name())
            .map(|(c, _, _)| c)
    }
    fn frame(&mut self, ctx: &Context) {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        let k = ctx.pixels_per_point().max(0.5);
        if !self.sized || (k - self.scale).abs() > 0.001 {
            let area = self.area();
            self.scale = k;
            self.sized = true;
            let v = self.cap.virt;
            self.sel = area.map(|m| local(m, v, k));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(
                v.left as f32 / k,
                v.top as f32 / k,
            )));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(self.bounds().size()));
        }
        let editing = self.sel.is_some() && matches!(self.drag, None | Some(Drag::Draw));
        let screen = if self.sel.is_none() {
            ctx.pointer_hover_pos()
                .and_then(|p| {
                    self.background
                        .iter()
                        .map(|(m, _)| local(*m, self.cap.virt, k))
                        .find(|r| r.contains(p))
                })
                .unwrap_or_else(|| self.display())
        } else {
            self.display()
        };
        let bar = self
            .sel
            .filter(|_| editing)
            .map(|s| Bar::layout(screen, s, self.show_color || self.tool == Tool::Text));
        let mut action = None;
        let mut typing = ctx.memory(|m| m.has_focus(egui::Id::new("annotation-text")));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::BLACK))
            .show(ctx, |ui| {
                let p = ui.painter().clone();
                let full = self.bounds();
                for (m, t) in &self.background {
                    t.paint(&p, local(*m, self.cap.virt, k).min, k);
                }
                let dim = Color32::from_black_alpha(142);
                if let Some(s) = self.sel {
                    for r in [
                        Rect::from_min_max(full.min, pos2(full.right(), s.top())),
                        Rect::from_min_max(pos2(0., s.bottom()), full.max),
                        Rect::from_min_max(pos2(0., s.top()), s.left_bottom()),
                        Rect::from_min_max(s.right_top(), pos2(full.right(), s.bottom())),
                    ] {
                        if r.is_positive() {
                            p.rect_filled(r, 0, dim);
                        }
                    }
                    if editing {
                        let clip = p.with_clip_rect(s.intersect(p.clip_rect()));
                        if let Some(image) = &self.image {
                            image.tiles.paint(&clip, s.min, k);
                        }
                        self.paint_anns(&clip, s);
                    }
                    p.rect_stroke(
                        s.expand(1.),
                        0,
                        Stroke::new(3_f32, Color32::from_black_alpha(210)),
                        StrokeKind::Outside,
                    );
                    p.rect_stroke(s, 0, Stroke::new(2_f32, ACCENT), StrokeKind::Outside);
                    for point in handle_points(s) {
                        p.circle_filled(point, 5., Color32::WHITE);
                        p.circle_stroke(point, 5., Stroke::new(1.5_f32, PANEL));
                    }
                    if let Some(m) = self.area().filter(|_| self.status.is_none()) {
                        let y = if s.top() - screen.top() > 42. {
                            s.top() - 24.
                        } else if bar.is_none() && screen.bottom() - s.bottom() > 96. {
                            s.bottom() + 24.
                        } else {
                            s.top() + 24.
                        };
                        chip(
                            &p,
                            screen,
                            pos2(s.left() + 52., y),
                            format!("{} × {}", m.width, m.height),
                            14.,
                            bar.as_ref().map(|b| b.panel),
                        );
                    }
                } else {
                    p.rect_filled(full, 0, Color32::from_black_alpha(54));
                    chip(
                        &p,
                        screen,
                        screen.center(),
                        format!(
                            "{}    ·    Ctrl+A — {}    ·    Esc — {}",
                            self.locale.t("screenshot_plugin.tooltip"),
                            self.locale.tr("весь экран", "full screen"),
                            self.locale.tr("отмена", "cancel")
                        ),
                        17.,
                        None,
                    );
                }
                if let Some(b) = &bar {
                    action = self.bar(ui, b);
                }
                if let Some(msg) = &self.status {
                    chip(
                        &p,
                        screen,
                        screen.center_top() + vec2(0., 32.),
                        msg.clone(),
                        14.,
                        bar.as_ref().map(|b| b.panel),
                    );
                }
            });
        typing |= ctx.memory(|m| m.has_focus(egui::Id::new("annotation-text")));
        let on_bar = |p| bar.as_ref().is_some_and(|b| b.panel.contains(p));
        if let Some(p) = ctx.pointer_hover_pos().filter(|p| !on_bar(*p)) {
            let cursor = match self.sel.and_then(|s| handle_at(s, p)) {
                Some(0 | 7) => CursorIcon::ResizeNwSe,
                Some(2 | 5) => CursorIcon::ResizeNeSw,
                Some(1 | 6) => CursorIcon::ResizeVertical,
                Some(_) => CursorIcon::ResizeHorizontal,
                None if self.tool == Tool::Move && self.sel.is_some_and(|s| s.contains(p)) => {
                    CursorIcon::Move
                }
                _ => CursorIcon::Crosshair,
            };
            ctx.set_cursor_icon(cursor);
        }
        for e in ctx.input(|i| i.events.clone()) {
            match e {
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    ..
                } => {
                    if pressed {
                        if !on_bar(pos) {
                            self.press(pos);
                        }
                    } else if self.drag.is_some() {
                        self.release(pos, ctx);
                    }
                }
                Event::PointerMoved(pos) if self.drag.is_some() => self.motion(pos),
                Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat,
                    ..
                } if !typing && self.drag.is_none() => {
                    if self.sel.is_some() && self.nudge(ctx, key, modifiers) {
                        continue;
                    }
                    if repeat {
                        continue;
                    }
                    if key == Key::A && modifiers.ctrl && !modifiers.alt && !modifiers.shift {
                        if let Some(m) = self.area() {
                            for ann in &mut self.anns {
                                ann.translate(
                                    m.left - self.cap.virt.left,
                                    m.top - self.cap.virt.top,
                                );
                            }
                        }
                        self.sel = Some(self.bounds());
                        self.refresh(ctx);
                    } else if self.sel.is_some() {
                        action = action.or_else(|| self.key(key, modifiers));
                    }
                }
                Event::Copy if !typing && editing && self.drag.is_none() => {
                    action = Some(Cmd::Copy)
                }
                _ => {}
            }
        }
        if let Some(cmd) = action {
            self.apply(cmd, ctx);
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.frame(ctx);
    }
}
fn handle_at(r: Rect, p: Pos2) -> Option<usize> {
    handle_points(r)
        .iter()
        .enumerate()
        .map(|(i, h)| (i, h.distance(p)))
        .filter(|(_, d)| *d <= (r.width().min(r.height()) * 0.24).clamp(2., 12.))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}
impl App {
    fn paint_anns(&self, painter: &egui::Painter, clip: Rect) {
        let c32 = |c: [u8; 4]| Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
        if let Some(a) = self.drawing.as_ref() {
            match a {
                Ann::Pen { pts, color, width } | Ann::Marker { pts, color, width } => {
                    let ps: Vec<Pos2> = pts
                        .iter()
                        .map(|p| {
                            clip.min + egui::vec2(p.0 as f32 / self.scale, p.1 as f32 / self.scale)
                        })
                        .collect();
                    if ps.len() >= 2 {
                        painter.add(egui::Shape::line(
                            ps,
                            Stroke::new(
                                *width as f32 / self.scale,
                                if matches!(a, Ann::Marker { .. }) {
                                    c32(*color).gamma_multiply(0.43)
                                } else {
                                    c32(*color)
                                },
                            ),
                        ));
                    }
                }
                Ann::Line { a, b, color, width } => {
                    painter.line_segment(
                        [
                            clip.min + egui::vec2(a.0 as f32 / self.scale, a.1 as f32 / self.scale),
                            clip.min + egui::vec2(b.0 as f32 / self.scale, b.1 as f32 / self.scale),
                        ],
                        Stroke::new(*width as f32 / self.scale, c32(*color)),
                    );
                }
                Ann::Arrow { a, b, color, width } => {
                    let p0 =
                        clip.min + egui::vec2(a.0 as f32 / self.scale, a.1 as f32 / self.scale);
                    let p1 =
                        clip.min + egui::vec2(b.0 as f32 / self.scale, b.1 as f32 / self.scale);
                    let st = Stroke::new(*width as f32 / self.scale, c32(*color));
                    painter.line_segment([p0, p1], st);
                    let dir = (p1 - p0).normalized();
                    let hl = (10.0 + 3. * (*width as f32)) / self.scale;
                    for ang in [2.6f32, -2.6f32] {
                        let rot = egui::vec2(
                            dir.x * ang.cos() - dir.y * ang.sin(),
                            dir.x * ang.sin() + dir.y * ang.cos(),
                        );
                        painter.line_segment([p1, p1 + rot * hl], st);
                    }
                }
                Ann::Rect { a, b, color, width } => {
                    let r = Rect::from_two_pos(
                        clip.min + egui::vec2(a.0 as f32 / self.scale, a.1 as f32 / self.scale),
                        clip.min + egui::vec2(b.0 as f32 / self.scale, b.1 as f32 / self.scale),
                    );
                    painter.rect_stroke(
                        r,
                        0.0,
                        Stroke::new(*width as f32 / self.scale, c32(*color)),
                        egui::StrokeKind::Middle,
                    );
                }
                Ann::Circle { a, b, color, width } => {
                    let p0 = egui::pos2(
                        clip.min.x + a.0 as f32 / self.scale,
                        clip.min.y + a.1 as f32 / self.scale,
                    );
                    let p1 = egui::pos2(
                        clip.min.x + b.0 as f32 / self.scale,
                        clip.min.y + b.1 as f32 / self.scale,
                    );
                    let c = egui::pos2((p0.x + p1.x) / 2.0, (p0.y + p1.y) / 2.0);
                    let radius = (p1 - p0).abs() * 0.5;
                    painter.add(egui::epaint::EllipseShape::stroke(
                        c,
                        radius,
                        Stroke::new(*width as f32 / self.scale, c32(*color)),
                    ));
                }
                Ann::Blur { a, b } => {
                    let pos = |a: (i32, i32)| clip.min + vec2(a.0 as f32, a.1 as f32) / self.scale;
                    let rect = Rect::from_two_pos(pos(*a), pos(*b));
                    painter.rect_filled(rect, 1, ACCENT.gamma_multiply(0.25));
                    painter.rect_stroke(rect, 1, Stroke::new(1_f32, ACCENT), StrokeKind::Inside);
                }
                Ann::Text {
                    pos,
                    text,
                    color,
                    size,
                } => {
                    painter.text(
                        egui::pos2(
                            clip.min.x + pos.0 as f32 / self.scale,
                            clip.min.y + pos.1 as f32 / self.scale,
                        ),
                        egui::Align2::LEFT_TOP,
                        text,
                        egui::FontId::proportional(*size as f32 / self.scale),
                        c32(*color),
                    );
                }
            }
        }
    }
}

fn handle_points(s: Rect) -> [Pos2; 8] {
    let cx = (s.min.x + s.max.x) / 2.0;
    let cy = (s.min.y + s.max.y) / 2.0;
    [
        egui::pos2(s.min.x, s.min.y),
        egui::pos2(cx, s.min.y),
        egui::pos2(s.max.x, s.min.y),
        egui::pos2(s.min.x, cy),
        egui::pos2(s.max.x, cy),
        egui::pos2(s.min.x, s.max.y),
        egui::pos2(cx, s.max.y),
        egui::pos2(s.max.x, s.max.y),
    ]
}

fn move_handle(r: Rect, idx: usize, p: Pos2, out: &mut Rect) {
    let mut min = r.min;
    let mut max = r.max;
    match idx {
        0 => {
            min.x = p.x;
            min.y = p.y;
        }
        1 => {
            min.y = p.y;
        }
        2 => {
            max.x = p.x;
            min.y = p.y;
        }
        3 => {
            min.x = p.x;
        }
        4 => {
            max.x = p.x;
        }
        5 => {
            min.x = p.x;
            max.y = p.y;
        }
        6 => {
            max.y = p.y;
        }
        7 => {
            max.x = p.x;
            max.y = p.y;
        }
        _ => {}
    }
    *out = Rect::from_min_max(min, max);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_monitor_edges_roundtrip() {
        let v = Monitor {
            left: -1920,
            top: -880,
            width: 4480,
            height: 2320,
        };
        let a = Monitor {
            left: -416,
            top: 15,
            width: 901,
            height: 612,
        };
        for scale in [1., 1.25, 1.5, 2.] {
            assert_eq!(physical(local(a, v, scale), v, scale), Some(a));
        }
    }
    #[test]
    fn handle_crossover() {
        let r = Rect::from_min_max(pos2(40., 40.), pos2(150., 150.));
        for (idx, p) in handle_points(r).into_iter().enumerate() {
            assert_eq!(handle_at(r, p), Some(idx));
            let mut out = r;
            move_handle(r, idx, pos2(200., 200.), &mut out);
            assert!(Rect::from_two_pos(out.min, out.max).is_positive());
        }
    }
    #[test]
    fn input_events_move_resize_undo() {
        let ctx = Context::default();
        let v = Monitor {
            left: -100,
            top: 0,
            width: 400,
            height: 300,
        };
        let cap = Capture {
            virt: v,
            scale: 1.,
            monitors: vec![crate::capture::CapturedMonitor {
                monitor: v,
                rgba: vec![255; 480000],
            }],
        };
        let mut app = App::new(
            &ctx,
            cap,
            Config::default(),
            Locale::load("ru").unwrap(),
            None,
        );
        app.press(pos2(300., 200.));
        app.release(pos2(20., 20.), &ctx);
        assert_eq!(app.area().unwrap().width, 280);
        app.press(pos2(60., 60.));
        app.release(pos2(90., 90.), &ctx);
        assert_eq!(app.anns.len(), 1);
        app.tool = Tool::Blur;
        app.press(pos2(50., 50.));
        app.release(pos2(110., 110.), &ctx);
        assert_eq!(app.anns.len(), 2);
        app.apply(Cmd::Undo, &ctx);
        assert_eq!(app.anns.len(), 1);
        assert_ne!(app.image.as_ref().unwrap().pixels[(40 * 280 + 40) * 4], 255);
        app.press(pos2(20., 20.));
        app.release(pos2(30., 30.), &ctx);
        assert_eq!(app.area().unwrap().width, 270);
        assert_ne!(app.image.as_ref().unwrap().pixels[(30 * 270 + 30) * 4], 255);
        app.tool = Tool::Move;
        app.press(pos2(65., 70.));
        app.release(pos2(400., 300.), &ctx);
        let b = app.area().unwrap();
        assert_eq!((b.left, b.top), (30, 130));
        assert!(app.key(Key::A, egui::Modifiers::CTRL).is_none());
        assert_eq!(
            app.key(Key::A, egui::Modifiers::NONE),
            Some(Cmd::Use(Tool::Arrow))
        );
    }
}
