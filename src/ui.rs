//! Theme, focus indicators and resolution-independent symbols.
use crate::config::{Config, Theme};
use egui::{pos2, vec2, Color32 as C, Rect, Stroke, StrokeKind};

pub fn theme(ctx: &egui::Context, cfg: &Config) {
    ctx.set_theme(match cfg.general.theme {
        Theme::System => egui::ThemePreference::System,
        Theme::Dark => egui::ThemePreference::Dark,
        Theme::Light => egui::ThemePreference::Light,
    });
    let k = cfg.general.text_percent.clamp(90, 150) as f32 / 100.;
    ctx.all_styles_mut(|s| {
        s.spacing.interact_size.y = (28. * k).max(28.);
        s.spacing.item_spacing = vec2(8., 7.);
        for (style, sz) in [
            (egui::TextStyle::Button, 14.),
            (egui::TextStyle::Body, 14.),
            (egui::TextStyle::Heading, 20.),
            (egui::TextStyle::Small, 13.),
        ] {
            s.text_styles
                .insert(style, egui::FontId::proportional(sz * k));
        }
        let v = &mut s.visuals;
        let dark = v.dark_mode;
        v.panel_fill = if dark {
            C::from_rgb(27, 30, 38)
        } else {
            C::from_rgb(247, 249, 252)
        };
        let fg = if dark {
            C::from_rgb(238, 242, 250)
        } else {
            C::from_rgb(30, 40, 58)
        };
        let accent = if dark {
            C::from_rgb(122, 208, 255)
        } else {
            C::from_rgb(0, 81, 158)
        };
        v.override_text_color = Some(fg);
        v.selection.bg_fill = if dark {
            C::from_rgb(24, 73, 102)
        } else {
            C::from_rgb(210, 233, 255)
        };
        v.selection.stroke = Stroke::new(1.5_f32, accent);
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = egui::CornerRadius::same(6);
            w.fg_stroke = Stroke::new(1.5_f32, fg);
            w.bg_stroke = Stroke::new(
                1_f32,
                if dark {
                    C::from_rgb(134, 148, 167)
                } else {
                    C::from_rgb(102, 113, 130)
                },
            );
        }
        v.widgets.hovered.bg_stroke = Stroke::new(2_f32, accent);
    });
}
pub fn install(ctx: &egui::Context, cfg: &Config) {
    theme(ctx, cfg);
    if let Some(data) = crate::editor::font_path().and_then(|s| std::fs::read(s).ok()) {
        let mut fonts = egui::FontDefinitions::default();
        fonts
            .font_data
            .insert("ui".into(), egui::FontData::from_owned(data).into());
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "ui".into());
        ctx.set_fonts(fonts);
    }
}
pub fn icon() -> egui::IconData {
    let image = image::load_from_memory(include_bytes!("../assets/app_icon.png"))
        .expect("embedded logo")
        .into_rgba8();
    egui::IconData {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Tool {
    Move,
    Pen,
    Line,
    Arrow,
    Rect,
    Marker,
    Text,
    Circle,
    Blur,
    Pixelate,
    Badge,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Cmd {
    Use(Tool),
    Color,
    /// Pen/line thickness level: index into `editor::STROKE_WIDTHS` (0..=2).
    /// Out-of-range values are clamped by the app.
    Stroke(u32),
    /// Text size level: index into `editor::TEXT_SIZES` (0..=2). Out-of-range
    /// values are clamped by the app.
    TextSize(u32),
    Undo,
    Redo,
    Save,
    SaveAs,
    Folder,
    Copy,
    Print,
    Close,
}
use Cmd::*;
use Tool::*;

impl Tool {
    /// Tools that draw with a selectable stroke width.
    pub fn uses_stroke(self) -> bool {
        matches!(self, Pen | Marker | Line | Arrow | Rect | Circle)
    }
}

pub const BUTTONS: [(Cmd, &str, &str); 20] = [
    (Use(Move), "", "V"),
    (Use(Pen), "edit_pencil", "P"),
    (Use(Line), "edit_line", "L"),
    (Use(Arrow), "edit_arrow", "A"),
    (Use(Rect), "edit_rect", "R"),
    (Use(Circle), "edit_circle", "O"),
    (Use(Marker), "edit_marker", "M"),
    (Use(Text), "edit_text", "T"),
    (Use(Blur), "edit_blur", "B"),
    (Use(Pixelate), "", "X"),
    (Use(Badge), "", "N"),
    (Color, "edit_color", ""),
    (Undo, "edit_undo", "Ctrl+Z"),
    (Redo, "", "Ctrl+Y"),
    (Copy, "copy", "Ctrl+C"),
    (Save, "save", "Ctrl+S"),
    (SaveAs, "", "Ctrl+Shift+S"),
    (Folder, "", "Ctrl+O"),
    (Print, "print", "Ctrl+P"),
    (Close, "cancel", "Esc"),
];
pub const SEPARATORS: [usize; 4] = [1, 11, 14, BUTTONS.len() - 1];
pub const ACCENT: C = C::from_rgb(92, 205, 255);
pub const PANEL: C = C::from_rgb(29, 34, 44);
pub const GLYPH: C = C::from_rgb(238, 242, 250);
pub const SELECT: C = C::from_rgb(20, 73, 101);
/// Backing strip of the style selector row inside the toolbar.
pub const STYLE: C = C::from_rgb(21, 25, 33);

// Anchor to the button, not the moving pointer. Paint only: the hint must
// never consume a click or cause hover to flicker when it covers another row.
pub fn toolbar_hint(resp: &egui::Response, text: &str) {
    if !resp.hovered() || text.is_empty() {
        return;
    }
    let ctx = &resp.ctx;
    let delay = ctx.style().interaction.tooltip_delay;
    let (down, elapsed) = ctx.input(|i| {
        (
            i.pointer.any_down(),
            i.pointer
                .time_since_last_movement()
                .min(i.pointer.time_since_last_click()),
        )
    });
    if down {
        return;
    }
    if elapsed < delay {
        ctx.request_repaint_after_secs(delay - elapsed);
        return;
    }
    let screen = ctx.screen_rect().shrink(4.0);
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        resp.id.with("hint"),
    ));
    let pad = vec2(9., 5.);
    let font = egui::TextStyle::Body.resolve(&ctx.style());
    let layout = |width: f32| {
        painter.layout(
            text.to_owned(),
            font.clone(),
            GLYPH,
            (width - 2. * pad.x).clamp(1., 360.),
        )
    };
    let mut galley = layout(screen.width());
    let button = resp.rect;
    let gap = 12.;
    let mut size = galley.size() + 2. * pad;
    let mut origin = pos2(button.center().x - size.x / 2., button.top() - gap - size.y);
    if origin.y < screen.top() {
        let left = button.left() - screen.left();
        let right = screen.right() - button.right();
        galley = layout(left.max(right) - gap);
        size = galley.size() + 2. * pad;
        origin.x = if right >= left {
            button.right() + gap
        } else {
            button.left() - gap - size.x
        };
        origin.y = button.center().y - size.y / 2.;
    }
    let origin = origin.min(screen.max - size).max(screen.min);
    let rect = Rect::from_min_size(origin, size);
    painter.rect_filled(rect, 5., PANEL);
    painter.rect_stroke(rect, 5., Stroke::new(1_f32, ACCENT), StrokeKind::Inside);
    painter.galley(origin + pad, galley, GLYPH);
}

pub fn button(
    ui: &mut egui::Ui,
    r: Rect,
    cmd: Cmd,
    tip: &str,
    active: bool,
    ink: C,
    enabled: bool,
) -> bool {
    let resp = ui.interact(
        r,
        ui.id().with(format!("tool{cmd:?}")),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, tip));
    let p = ui.painter();
    let hot = resp.hovered() && enabled;
    if active || hot {
        p.rect_filled(
            r,
            7,
            if active {
                SELECT
            } else if cmd == Close {
                C::from_rgb(150, 38, 53)
            } else {
                C::from_rgb(60, 70, 86)
            },
        );
    }
    if active {
        p.rect_filled(
            Rect::from_center_size(r.center_bottom() - vec2(0., 2.), vec2(14., 2.)),
            1,
            ACCENT,
        );
    }
    if resp.has_focus() {
        p.rect_stroke(r, 7, Stroke::new(2_f32, C::WHITE), StrokeKind::Inside);
    }
    let c = if !enabled {
        C::from_gray(128)
    } else if active {
        ACCENT
    } else {
        GLYPH
    };
    let st = Stroke::new(1.8_f32, c);
    let o = r.center() - vec2(10., 10.);
    let pt = |x: f32, y: f32| o + vec2(x, y);
    let line = |x, y, u, v| {
        p.line_segment([pt(x, y), pt(u, v)], st);
    };
    let rect = |x, y, u, v| {
        p.rect_stroke(
            Rect::from_min_max(pt(x, y), pt(u, v)),
            1,
            st,
            StrokeKind::Middle,
        );
    };
    match cmd {
        Use(Move) => {
            line(1., 10., 19., 10.);
            line(10., 1., 10., 19.);
            for k in [-1., 1.] {
                line(10., 1., 10. + k * 3., 4.);
                line(10., 19., 10. + k * 3., 16.);
                line(1., 10., 4., 10. + k * 3.);
                line(19., 10., 16., 10. + k * 3.);
            }
        }
        Use(Pen) => {
            line(2., 18., 3., 13.);
            line(3., 13., 14., 2.);
            line(14., 2., 18., 6.);
            line(18., 6., 7., 17.);
            line(7., 17., 2., 18.);
            line(11., 5., 15., 9.);
        }
        Use(Line) => line(3., 17., 17., 3.),
        Use(Arrow) => {
            line(3., 17., 17., 3.);
            line(8., 3., 17., 3.);
            line(17., 3., 17., 12.);
        }
        Use(Rect) => rect(2., 4., 18., 16.),
        Use(Circle) => {
            p.circle_stroke(r.center(), 7.5, st);
        }
        Use(Marker) => {
            line(3., 12., 13., 2.);
            line(13., 2., 18., 7.);
            line(18., 7., 8., 17.);
            line(8., 17., 3., 12.);
            line(2., 16., 5., 13.);
            line(1., 19., 11., 19.);
        }
        Use(Text) => {
            line(3., 3., 17., 3.);
            line(10., 3., 10., 17.);
            line(6., 17., 14., 17.);
            line(3., 3., 3., 6.);
            line(17., 3., 17., 6.);
        }
        Use(Blur) => {
            for x in 0..3 {
                for y in 0..3 {
                    p.rect_filled(
                        Rect::from_center_size(
                            pt(4. + x as f32 * 6., 4. + y as f32 * 6.),
                            vec2(4., 4.),
                        ),
                        1,
                        if (x + y) % 2 == 0 {
                            c
                        } else {
                            c.gamma_multiply(0.6)
                        },
                    );
                }
            }
        }
        Use(Pixelate) => {
            // Four coarse mosaic cells: clearly coarser than the blur grid.
            for (kx, ky) in [(0., 0.), (1., 0.), (0., 1.), (1., 1.)] {
                let min = pt(2. + kx * 9., 2. + ky * 9.);
                p.rect_filled(Rect::from_min_size(min, vec2(8., 8.)), 1, c);
                p.rect_filled(
                    Rect::from_min_size(min + vec2(2.5, 2.5), vec2(3., 3.)),
                    0,
                    if kx == ky {
                        c.gamma_multiply(0.35)
                    } else {
                        c.gamma_multiply(0.7)
                    },
                );
            }
        }
        Use(Badge) => {
            p.circle_stroke(r.center(), 8.5, st);
            line(10., 5.5, 10., 14.5);
            line(8., 7.5, 10., 5.5);
            line(7.5, 14.5, 12.5, 14.5);
        }
        // Style levels are painted by the coordinator's selector row, never
        // as fixed toolbar cells.
        Stroke(_) | TextSize(_) => {}
        Color => {
            p.circle_filled(r.center(), 8., ink);
            p.circle_stroke(r.center(), 8.5, Stroke::new(1_f32, GLYPH));
        }
        Undo | Redo => {
            let pt = |x: f32, y| pt(if cmd == Redo { 20. - x } else { x }, y);
            let line = |x, y, u, v| {
                p.line_segment([pt(x, y), pt(u, v)], st);
            };
            line(2., 7., 7., 2.);
            line(2., 7., 7., 12.);
            line(2., 7., 13., 7.);
            p.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [pt(13., 7.), pt(20., 7.), pt(20., 17.), pt(12., 17.)],
                false,
                C::TRANSPARENT,
                st,
            ));
            line(12., 17., 7., 17.);
        }
        Copy => {
            rect(7., 7., 18., 18.);
            line(3., 13., 2., 13.);
            line(2., 13., 2., 2.);
            line(2., 2., 13., 2.);
            line(13., 2., 13., 4.);
        }
        Save => {
            rect(2., 2., 18., 18.);
            rect(6., 2., 13., 7.);
            rect(6., 12., 14., 18.);
        }
        SaveAs => {
            line(2., 18., 2., 2.);
            line(2., 2., 17., 2.);
            line(17., 2., 17., 5.);
            rect(6., 2., 13., 7.);
            line(2., 18., 7., 18.);
            line(9., 18., 10., 14.);
            line(10., 14., 16., 8.);
            line(16., 8., 19., 11.);
            line(19., 11., 13., 17.);
            line(13., 17., 9., 18.);
        }
        Folder => {
            line(2., 17., 2., 3.);
            line(2., 3., 8., 3.);
            line(8., 3., 10., 6.);
            line(10., 6., 17., 6.);
            line(17., 6., 17., 9.);
            line(5., 9., 19., 9.);
            line(19., 9., 16., 17.);
            line(16., 17., 2., 17.);
            line(2., 17., 5., 9.);
        }
        Print => {
            rect(5., 2., 15., 7.);
            line(2., 7., 18., 7.);
            line(2., 7., 2., 14.);
            line(18., 7., 18., 14.);
            line(2., 14., 5., 14.);
            line(18., 14., 15., 14.);
            rect(5., 11., 15., 18.);
        }
        Close => {
            line(4., 4., 16., 16.);
            line(4., 16., 16., 4.);
        }
    }
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    toolbar_hint(&resp, tip);
    resp.clicked() && enabled
}

/// Smallest usable width of one selector cell; below this the whole row is
/// hidden instead of being squeezed into unreadable slivers.
pub const MIN_CELL: f32 = 22.;

/// Split a strip into three equal selector cells separated by `gap`.
///
/// Returns `[None; 3]` when the strip cannot give every cell at least
/// [`MIN_CELL`] width, when its size is not positive, or when any input is
/// NaN or infinite: the caller then paints nothing, so a narrow bar never
/// shows clipped controls. Arithmetic is done in `f64` and rounded once, so
/// the first cell starts exactly at `row.min.x` and the last one ends at
/// `row.max().x` within 0.01 px.
pub fn cells(row: Rect, gap: f32) -> [Option<Rect>; 3] {
    const HIDDEN: [Option<Rect>; 3] = [None; 3];
    let (x, y, w, h) = (row.min.x, row.min.y, row.width(), row.height());
    if ![x, y, w, h, gap].iter().all(|v| v.is_finite()) || w <= 0. || h <= 0. {
        return HIDDEN;
    }
    let gap = gap.max(0.);
    let cell_w = (f64::from(w) - 2. * f64::from(gap)) / 3.;
    if cell_w < f64::from(MIN_CELL) {
        return HIDDEN;
    }
    std::array::from_fn(|i| {
        Some(Rect::from_min_size(
            pos2(
                (f64::from(x) + i as f64 * (cell_w + f64::from(gap))) as f32,
                y,
            ),
            vec2(cell_w as f32, h),
        ))
    })
}

/// One source of truth for painting and hit testing, including narrow displays.
pub struct Bar {
    pub panel: Rect,
    pub buttons: [Rect; BUTTONS.len()],
    /// Selector row for stroke thickness or text size; `None` when it does
    /// not fit the panel or the screen.
    pub style: Option<Rect>,
    /// Palette or text-entry row; `None` when the caller reserves no such row.
    pub extra: Option<Rect>,
}
impl Bar {
    pub fn layout(screen: Rect, sel: Rect, style_row: bool, extra_row: bool) -> Self {
        let cols = if screen.width() >= BUTTONS.len() as f32 * 38. + 40. {
            BUTTONS.len()
        } else {
            (((screen.width() - 20.) / 38.).floor() as usize).clamp(1, 9)
        };
        let rows = BUTTONS.len().div_ceil(cols);
        let w = cols as f32 * 38. + if rows == 1 { 32. } else { 12. };
        let extra_h = if extra_row { 42. } else { 0. };
        let rows_h = 12. + 38. * rows as f32;
        // The selector row is reserved only when three usable cells fit and
        // the taller panel still fits the screen; otherwise it is omitted and
        // nothing is clipped.
        let style_rect = Rect::from_min_size(pos2(0., 0.), vec2(w - 16., 34.));
        let style = style_row
            && cells(style_rect, 4.).iter().all(Option::is_some)
            && rows_h + 38. + extra_h <= screen.height() - 10.;
        let h = rows_h + if style { 38. } else { 0. } + extra_h;
        let x = (sel.center().x - w / 2.).clamp(
            screen.left() + 4.,
            (screen.right() - w - 4.).max(screen.left() + 4.),
        );
        let y = if sel.bottom() + h + 16. <= screen.bottom() {
            sel.bottom() + 12.
        } else if sel.top() - h - 16. >= screen.top() {
            sel.top() - h - 12.
        } else {
            screen.bottom() - h - 10.
        };
        let panel = Rect::from_min_size(pos2(x, y.max(screen.top() + 3.)), vec2(w, h));
        let buttons = std::array::from_fn(|i| {
            let dx = if rows == 1 {
                SEPARATORS.iter().filter(|&&j| i >= j).count() as f32 * 5.
            } else {
                0.
            };
            Rect::from_min_size(
                panel.min
                    + vec2(
                        7. + (i % cols) as f32 * 38. + dx,
                        7. + (i / cols) as f32 * 38.,
                    ),
                vec2(36., 36.),
            )
        });
        let style = style.then(|| {
            Rect::from_min_size(
                panel.left_bottom() + vec2(8., -extra_h - 38. + 2.),
                vec2(w - 16., 34.),
            )
        });
        let extra = Rect::from_min_size(panel.left_bottom() + vec2(8., -39.), vec2(w - 16., 36.));
        let extra = (extra_h > 0.).then_some(extra);
        Self {
            panel,
            buttons,
            style,
            extra,
        }
    }

    /// The three selector cells of the style row, or three `None`s.
    pub fn style_cells(&self) -> [Option<Rect>; 3] {
        self.style.map_or([None; 3], |r| cells(r, 4.))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn lum(c: C) -> f64 {
        let v = |x: u8| {
            let v = x as f64 / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * v(c.r()) + 0.7152 * v(c.g()) + 0.0722 * v(c.b())
    }

    #[test]
    fn toolbar_hint_avoids_button_and_stays_on_screen() {
        let ctx = egui::Context::default();
        let tip = "Сохранить как… (Ctrl+Shift+S)";
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(320., 200.));
        for (i, (x, y)) in [(6., 152.), (278., 152.), (6., 6.), (278., 6.)]
            .into_iter()
            .enumerate()
        {
            let r = Rect::from_min_size(pos2(x, y), vec2(36., 34.));
            for dt in [0., 1.] {
                let mut input = egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(3. * i as f64 + dt),
                    ..Default::default()
                };
                if dt == 0. {
                    input.events.push(egui::Event::PointerMoved(r.center()));
                }
                let output = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        assert!(!button(ui, r, Cmd::SaveAs, tip, false, GLYPH, true));
                    });
                });
                let text = output.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == tip => {
                        Some(t.visual_bounding_rect())
                    }
                    _ => None,
                });
                if dt == 0. {
                    assert!(text.is_none());
                    continue;
                }
                let bounds = text.expect("visible hint after delay");
                assert!(screen.contains_rect(bounds));
                if y > 100. {
                    assert!(bounds.bottom() < r.top());
                } else if x < 100. {
                    assert!(bounds.left() > r.right());
                } else {
                    assert!(bounds.right() < r.left());
                }
            }
        }
    }

    #[test]
    fn cells_split_a_strip_into_three_equal_parts() {
        let row = Rect::from_min_size(pos2(10., 20.), vec2(300., 34.));
        let c = cells(row, 4.);
        let got: Vec<Rect> = c.iter().map(|r| r.unwrap()).collect();
        assert_eq!(got[0].min.x, 10.);
        assert!((got[0].width() - (300. - 8.) / 3.).abs() < 0.01);
        for (i, r) in got.iter().enumerate() {
            assert_eq!(r.min.y, 20.);
            assert_eq!(r.height(), 34.);
            // Widths are built from one f64 share; `Rect::width` re-derives
            // them from rounded edges, so allow float dust, not a real gap.
            assert!(
                (r.width() - got[0].width()).abs() < 0.05,
                "cell {i} width {} vs {}",
                r.width(),
                got[0].width()
            );
            assert!(row.contains_rect(*r));
        }
        for i in 0..2 {
            assert!(got[i + 1].min.x - got[i].max.x >= 4. - 0.01);
            assert!(!got[i].intersects(got[i + 1]));
        }
        assert!((got[2].max.x - row.max.x).abs() <= 0.01);

        // The threshold: 3 * 22 + 2 * 4 = 74 px is enough, 73.9 is not.
        assert!(cells(Rect::from_min_size(pos2(0., 0.), vec2(74., 34.)), 4.)
            .iter()
            .all(Option::is_some));
        for w in [73.9, 0., -5., 100.] {
            let gap = if w == 100. { 100. } else { 4. };
            assert_eq!(
                cells(Rect::from_min_size(pos2(0., 0.), vec2(w, 34.)), gap),
                [None; 3],
                "w={w} gap={gap}"
            );
        }
        // Non-finite geometry hides the row instead of panicking or drifting.
        for bad in [
            Rect::from_min_size(pos2(f32::NAN, 0.), vec2(300., 34.)),
            Rect::from_min_size(pos2(0., 0.), vec2(300., f32::INFINITY)),
            Rect::from_min_size(pos2(0., 0.), vec2(300., 0.)),
        ] {
            assert_eq!(cells(bad, 4.), [None; 3], "{bad:?}");
        }
        assert_eq!(
            cells(Rect::from_min_size(pos2(0., 0.), vec2(300., 34.)), f32::NAN),
            [None; 3]
        );
        // A negative gap collapses to zero instead of overlapping cells.
        let tight = cells(Rect::from_min_size(pos2(0., 0.), vec2(300., 34.)), -3.);
        assert!(tight.iter().all(Option::is_some));
        assert_eq!(tight[1].unwrap().min.x, tight[0].unwrap().max.x);
    }

    #[test]
    fn selector_row_fits_or_is_absent() {
        for height in [350., 250., 420.] {
            for w in [
                300., 390., 568., 612., 685., 686., 700., 723., 724., 1280., 2560.,
            ] {
                let screen = Rect::from_min_size(pos2(55., 30.), vec2(w, height));
                for corner in [
                    screen.left_top(),
                    screen.right_bottom(),
                    screen.center(),
                    screen.left_bottom(),
                    screen.right_top(),
                ] {
                    for style in [true, false] {
                        for extra in [true, false] {
                            let b = Bar::layout(
                                screen,
                                Rect::from_center_size(corner, vec2(40., 50.)),
                                style,
                                extra,
                            );
                            assert!(
                                screen.contains_rect(b.panel),
                                "panel escapes {w}x{height}: {:?}",
                                b.panel
                            );
                            for (i, r) in b.buttons.iter().enumerate() {
                                assert!(
                                    r.width() >= 32.
                                        && r.height() >= 32.
                                        && b.panel.contains_rect(*r)
                                );
                                assert!(!b.buttons[..i].iter().any(|a| a.intersects(*r)));
                                assert!(b
                                    .style
                                    .is_none_or(|s| !s.intersects(*r) && b.panel.contains_rect(s)));
                            }
                            // The palette/text row never collides with the
                            // selector row either.
                            assert!(b.style.zip(b.extra).is_none_or(|(s, e)| !s.intersects(e)));
                            assert_eq!(b.extra.is_some(), extra);
                            let cells = b.style_cells();
                            match b.style {
                                None => assert!(cells.iter().all(Option::is_none)),
                                Some(row) => {
                                    assert!(selector_sits_below_buttons(&b, row));
                                    for c in cells.iter().flatten() {
                                        assert!(c.width() >= MIN_CELL - 0.01);
                                        assert!(row.contains_rect(*c));
                                        assert!(b.panel.contains_rect(*c));
                                    }
                                    for i in 0..2 {
                                        assert!(!cells[i]
                                            .unwrap()
                                            .intersects(cells[i + 1].unwrap()));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// Selector presence must match the fit rule, not merely "never crashed":
    /// a test that only ever sees `None` would pass with the row removed.
    #[test]
    fn selector_row_presence_matches_the_fit_rule() {
        let sel = Rect::from_center_size(pos2(200., 180.), vec2(40., 50.));
        let shown = |w: f32, h: f32, extra: bool| {
            Bar::layout(
                Rect::from_min_size(pos2(0., 0.), vec2(w, h)),
                sel,
                true,
                extra,
            )
            .style
            .is_some()
        };
        // 300 px wide: seven columns, three button rows - the row fits with
        // and without the palette row.
        assert!(shown(300., 350., true), "300x350 with palette");
        assert!(shown(300., 350., false), "300x350 without palette");
        // 134-171 px: three columns but seven rows, so 358 px of a 350 px
        // screen would be needed as soon as the palette row is present.
        assert!(!shown(150., 350., true), "150x350 with palette");
        assert!(shown(150., 350., false), "150x350 without palette");
        // 96-133 px: two columns, cells fall below 22 px.
        assert!(!shown(120., 500., false), "120x500 without palette");
        // A 300 px wide screen only 205 px tall cannot hold the taller panel.
        assert!(!shown(300., 205., true), "300x205 with palette");
        // One row of twenty buttons always fits.
        assert!(shown(1280., 200., true), "1280x200 with palette");
        // Never invent a row that was not requested.
        let none = Bar::layout(
            Rect::from_min_size(pos2(0., 0.), vec2(1280., 800.)),
            sel,
            false,
            true,
        );
        assert!(none.style.is_none() && none.style_cells().iter().all(Option::is_none));
    }

    /// The style row sits below the last button row and above the extra row.
    fn selector_sits_below_buttons(b: &Bar, row: Rect) -> bool {
        b.buttons
            .iter()
            .all(|r| !r.intersects(row) && r.bottom() <= row.top() + 0.01)
            && b.extra.is_none_or(|e| !e.intersects(row))
            && b.panel.contains_rect(row)
    }

    #[test]
    fn contrast() {
        for (a, b) in [
            (GLYPH, PANEL),
            (ACCENT, SELECT),
            (C::WHITE, C::from_rgb(0, 89, 171)),
            (C::from_rgb(238, 242, 250), C::from_rgb(27, 30, 38)),
            (C::from_rgb(30, 40, 58), C::from_rgb(247, 249, 252)),
        ] {
            let ratio = (lum(a).max(lum(b)) + 0.05) / (lum(a).min(lum(b)) + 0.05);
            println!("{a:?}/{b:?}={ratio:.2}:1");
            assert!(ratio >= 4.5);
        }
    }
}
