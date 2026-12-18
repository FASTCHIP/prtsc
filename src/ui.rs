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
    Strength(u32),
    Flip,
    Rotate,
    Undo,
    Redo,
    Save,
    SaveAs,
    Copy,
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

pub const BUTTONS: [(Cmd, &str, &str); 19] = [
    (Rotate, "", "F7"),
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
    (Close, "cancel", "Esc"),
];
pub const SEPARATORS: [usize; 4] = [2, 12, 15, BUTTONS.len() - 1];
pub const ACCENT: C = C::from_rgb(92, 205, 255);
pub const PANEL: C = C::from_rgb(27, 34, 47);
pub const GLYPH: C = C::from_rgb(238, 242, 250);
pub const SELECT: C = C::from_rgb(20, 73, 101);
/// Backing strip of the style selector row inside the toolbar.
pub const STYLE: C = C::from_rgb(21, 25, 33);
#[derive(Clone, Copy)]
pub struct Chrome {
    pub bg: C,
    pub fg: C,
    pub accent: C,
    pub selected: C,
    pub hover: C,
    pub border: C,
    pub well: C,
}
impl Chrome {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                bg: PANEL,
                fg: GLYPH,
                accent: ACCENT,
                selected: SELECT,
                hover: C::from_rgb(54, 66, 85),
                border: C::from_rgb(85, 96, 115),
                well: STYLE,
            }
        } else {
            Self {
                bg: C::from_rgb(250, 252, 255),
                fg: C::from_rgb(29, 45, 65),
                accent: C::from_rgb(0, 83, 151),
                selected: C::from_rgb(211, 234, 255),
                hover: C::from_rgb(225, 232, 242),
                border: C::from_rgb(160, 176, 194),
                well: C::from_rgb(232, 239, 248),
            }
        }
    }
}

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
    let theme = Chrome::new(ui.visuals().dark_mode);
    let hot = resp.hovered() && enabled;
    if cmd == Copy {
        p.rect_filled(
            r,
            8,
            if hot {
                C::from_rgb(0, 78, 157)
            } else {
                C::from_rgb(9, 99, 195)
            },
        );
    }
    if (active || hot) && cmd != Copy {
        p.rect_filled(
            r,
            7,
            if active {
                theme.selected
            } else if cmd == Close {
                C::from_rgb(150, 38, 53)
            } else {
                theme.hover
            },
        );
    }
    if active {
        p.rect_filled(
            Rect::from_center_size(r.center_bottom() - vec2(0., 2.), vec2(14., 2.)),
            1,
            theme.accent,
        );
    }
    if resp.has_focus() {
        p.rect_stroke(r, 7, Stroke::new(2_f32, theme.fg), StrokeKind::Inside);
    }
    let c = if !enabled {
        C::from_gray(128)
    } else if cmd == Copy || (cmd == Close && hot) {
        C::WHITE
    } else if active {
        theme.accent
    } else {
        theme.fg
    };
    let st = Stroke::new(1.8_f32, c);
    let o = if cmd == Copy && r.width() > 50. {
        r.left_center() + vec2(7., -10.)
    } else {
        r.center() - vec2(10., 10.)
    };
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
        Rotate => {
            rect(1., 1., 6., 12.);
            rect(8., 14., 19., 19.);
            line(10., 3., 16., 3.);
            line(16., 3., 16., 10.);
            line(13., 7., 16., 10.);
            line(19., 7., 16., 10.);
        }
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
        Stroke(_) | TextSize(_) | Strength(_) | Flip => {}
        Color => {
            p.circle_filled(r.center(), 8., if enabled { ink } else { theme.well });
            p.circle_stroke(
                r.center(),
                8.5,
                Stroke::new(1_f32, if enabled { theme.fg } else { theme.border }),
            );
            if !enabled {
                line(3., 17., 17., 3.);
            }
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
            if r.width() > 50. {
                let title = tip.split('·').next().unwrap_or(tip).trim();
                let galley =
                    p.layout_no_wrap(title.to_owned(), egui::FontId::proportional(13.), C::WHITE);
                if galley.size().x < r.width() - 37. {
                    p.galley(
                        r.left_center() + vec2(32., -galley.size().y / 2.),
                        galley,
                        C::WHITE,
                    );
                } else {
                    p.text(
                        r.center() + vec2(10., 0.),
                        egui::Align2::CENTER_CENTER,
                        "Ctrl+C",
                        egui::FontId::proportional(13.),
                        C::WHITE,
                    );
                }
            }
            rect(7., 7., 18., 18.);
            line(3., 13., 2., 13.);
            line(2., 13., 2., 2.);
            line(2., 2., 13., 2.);
            line(13., 2., 13., 4.);
        }
        Save => {
            line(10., 1., 10., 13.);
            line(5., 8., 10., 13.);
            line(15., 8., 10., 13.);
            line(2., 14., 2., 18.);
            line(2., 18., 18., 18.);
            line(18., 18., 18., 14.);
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
    pub main: Rect,
    pub props: Option<Rect>,
    pub palette: Option<Rect>,
    pub flip: Option<Rect>,
    /// Top in horizontal mode, left in vertical mode.
    pub above: bool,
    pub buttons: [Rect; BUTTONS.len()],
    /// Selector row for stroke thickness or text size; `None` when it does
    /// not fit the panel or the screen.
    pub style: Option<Rect>,
    /// Palette or text-entry row; `None` when the caller reserves no such row.
    pub extra: Option<Rect>,
}
impl Bar {
    #[cfg(test)]
    pub fn layout(screen: Rect, sel: Rect, style: bool, extra: bool) -> Self {
        Self::place(screen, sel, style, extra, None)
    }
    pub fn place(
        screen: Rect,
        sel: Rect,
        style_row: bool,
        extra_row: bool,
        preferred: Option<bool>,
    ) -> Self {
        if screen.width() >= 220.
            && screen.width() < 320.
            && screen.height() >= 170.
            && screen.height() < 240.
        {
            // Standard rows leave no room for an input field: pack into three instead.
            let pitch = (screen.height() - 148.).max(0.) / 3.;
            let pitch = pitch.clamp(20., 30.);
            let stride = ((screen.width() - 20.) / 7.).min(38.);
            let w = stride * 7. + 12.;
            let h = pitch * 3. + 8.;
            let above = preferred.unwrap_or(sel.center().y > screen.center().y);
            let x = screen.center().x - w / 2.;
            let y = if above {
                screen.top() + 3.
            } else {
                screen.bottom() - 3. - h
            };
            let main = Rect::from_min_size(pos2(x, y), vec2(w, h));
            let buttons = std::array::from_fn(|i| {
                Rect::from_min_size(
                    main.min + vec2(7. + (i % 7) as f32 * stride, 5. + (i / 7) as f32 * pitch),
                    vec2(stride - 2., pitch - 2.),
                )
            });
            let ph = (screen.height() - h - 44.).min(78.);
            let py = if above {
                main.bottom() + 3.
            } else {
                main.top() - 3. - ph
            };
            let props = Rect::from_min_size(pos2(x, py), vec2(w, ph));
            let extra = extra_row.then(|| {
                Rect::from_min_size(
                    pos2(
                        x,
                        if above {
                            props.bottom() + 3.
                        } else {
                            props.top() - 35.
                        },
                    ),
                    vec2(w, 32.),
                )
            });
            return Self::assemble(main, buttons, Some(props), extra, above, style_row);
        }
        let cols = if screen.width() >= BUTTONS.len() as f32 * 38. + 40. {
            BUTTONS.len()
        } else {
            (((screen.width() - 20.) / 38.).floor() as usize).clamp(1, 9)
        };
        let rows = BUTTONS.len().div_ceil(cols);
        let label = if rows == 1 && screen.width() >= 852. {
            90.
        } else {
            0.
        };
        let w = cols as f32 * 38. + if rows == 1 { 32. + label } else { 12. };
        let rows_h = 12. + 38. * rows as f32;
        // Reserve the largest stack when choosing a side. Only the outer
        // edge grows when the text field opens; command targets never move.
        let narrow = w < 310.;
        let ph = if narrow { 84. } else { 50. };
        let has_props = rows_h + ph + 10. <= screen.height();
        let reserve = if has_props { ph } else { 0. };
        let max_h = rows_h
            + reserve
            + if rows_h + reserve + 52. <= screen.height() {
                42.
            } else {
                0.
            };
        let above = preferred.unwrap_or_else(|| {
            sel.bottom() + max_h + 16. > screen.bottom()
                && (sel.top() - max_h - 16. >= screen.top()
                    || sel.top() - screen.top() > screen.bottom() - sel.bottom())
        });
        let x = (sel.center().x - w / 2.).clamp(
            screen.left() + 4.,
            (screen.right() - w - 4.).max(screen.left() + 4.),
        );
        let low = screen.top() + 5. + if above { max_h - rows_h } else { 0. };
        let high = screen.bottom() - 5. - if above { rows_h } else { max_h };
        let ideal = if above {
            sel.top() - 12. - rows_h
        } else {
            sel.bottom() + 12.
        };
        let y = ideal.clamp(low, high.max(low));
        let main = Rect::from_min_size(pos2(x, y), vec2(w, rows_h));
        let buttons = std::array::from_fn(|i| {
            let dx = if rows == 1 {
                SEPARATORS.iter().filter(|&&j| i >= j).count() as f32 * 5.
            } else {
                0.
            };
            let after = if i > 15 { label } else { 0. };
            Rect::from_min_size(
                main.min
                    + vec2(
                        7. + (i % cols) as f32 * 38. + dx + after,
                        7. + (i / cols) as f32 * 38.,
                    ),
                vec2(if i == 15 { 36. + label } else { 36. }, 36.),
            )
        });
        let row = |offset: f32, h: f32, width: f32| {
            Rect::from_center_size(
                pos2(
                    main.center().x,
                    if above {
                        main.top() - offset - h / 2.
                    } else {
                        main.bottom() + offset + h / 2.
                    },
                ),
                vec2(width, h),
            )
        };
        let props = has_props.then(|| row(6., ph - 6., w.min(472.)));
        let extra = extra_row.then(|| {
            row(
                if max_h >= rows_h + reserve + 42. {
                    reserve + 4.
                } else {
                    4.
                },
                36.,
                (w - 16.).min(472.),
            )
        });
        let props = props.filter(|_| !extra_row || max_h >= rows_h + reserve + 42.);
        Self::assemble(main, buttons, props, extra, above, style_row)
    }

    /// Keep the tool rail beside the selection. The property strip uses
    /// the remaining width, never the rail's button or pointer area.
    pub fn vertical(
        screen: Rect,
        sel: Rect,
        style_row: bool,
        extra_row: bool,
        preferred: Option<bool>,
    ) -> Self {
        let count = BUTTONS.len();
        let available = (screen.height() - 22.).max(1.);
        let single = available >= count as f32 * 34. + 20.;
        let compact = screen.width() < 320.
            && screen.height() < 240.
            && screen.width() >= 220.
            && screen.height() >= 170.;
        let rows = if compact {
            count.div_ceil(3)
        } else if single {
            count
        } else {
            let capacity = ((available / 38.) as usize).clamp(1, count - 1);
            count.div_ceil(count.div_ceil(capacity))
        };
        let cols = count.div_ceil(rows);
        let gaps = if single { 20. } else { 0. };
        let pitch = ((available - gaps) / rows as f32).min(38.);
        let h = rows as f32 * pitch + gaps + 12.;
        let stride = if compact { 30. } else { 38. };
        let w = cols as f32 * stride + 12.;
        let left_space = sel.left() - screen.left();
        let right_space = screen.right() - sel.right();
        let left = preferred.unwrap_or(right_space < w + 16. && left_space > right_space);
        let x = if left {
            sel.left() - 12. - w
        } else {
            sel.right() + 12.
        };
        let x = x.clamp(
            screen.left() + 4.,
            (screen.right() - w - 4.).max(screen.left() + 4.),
        );
        let y = (sel.center().y - h / 2.).clamp(
            screen.top() + 5.,
            (screen.bottom() - h - 5.).max(screen.top() + 5.),
        );
        let main = Rect::from_min_size(pos2(x, y), vec2(w, h));
        let buttons = std::array::from_fn(|i| {
            let gap = if single {
                SEPARATORS.iter().filter(|&&j| i >= j).count() as f32 * 5.
            } else {
                0.
            };
            Rect::from_min_size(
                main.min
                    + vec2(
                        7. + (i / rows) as f32 * stride,
                        7. + (i % rows) as f32 * pitch + gap,
                    ),
                vec2(stride - 2., pitch - 2.),
            )
        });
        let (lo, hi) = if left {
            (main.right() + 6., screen.right() - 4.)
        } else {
            (screen.left() + 4., main.left() - 6.)
        };
        // If a forced side puts the rail inside the frame, use the larger clear span.
        let (lo, hi) = if hi - lo < 310. && screen.width() > 2. * (hi - lo) + w + 20. {
            if left {
                (screen.left() + 4., main.left() - 6.)
            } else {
                (main.right() + 6., screen.right() - 4.)
            }
        } else {
            (lo, hi)
        };
        let width = (hi - lo).clamp(0., 472.);
        let ph = if width < 310. { 78. } else { 44. };
        let px = (sel.center().x - width / 2.).clamp(lo, (hi - width).max(lo));
        let up = sel.bottom() + ph + 58. > screen.bottom()
            && sel.top() - screen.top() > screen.bottom() - sel.bottom();
        let py = if up {
            sel.top() - 12. - ph
        } else {
            sel.bottom() + 12.
        };
        let low = screen.top() + if up { 47. } else { 5. };
        let high = screen.bottom() - ph - if up { 5. } else { 47. };
        let py = py.clamp(low, high.max(low));
        let props = (width >= 88.).then(|| Rect::from_min_size(pos2(px, py), vec2(width, ph)));
        let extra = extra_row.then(|| {
            Rect::from_min_size(
                pos2(px, if up { py - 42. } else { py + ph + 6. }),
                vec2(width, 36.),
            )
        });
        Self::assemble(main, buttons, props, extra, left, style_row)
    }
    fn assemble(
        main: Rect,
        buttons: [Rect; BUTTONS.len()],
        props: Option<Rect>,
        extra: Option<Rect>,
        above: bool,
        style_row: bool,
    ) -> Self {
        let narrow = props.is_some_and(|p| p.width() < 310.);
        let flip = props
            .filter(|r| r.width() >= 410.)
            .map(|r| Rect::from_center_size(r.right_center() - vec2(22., 0.), vec2(32., 32.)));
        let mut style = None;
        let mut palette = None;
        if let Some(r) = props {
            let mut line = r.shrink2(vec2(if narrow { 8. } else { 6. }, 5.));
            if flip.is_some() {
                line.max.x -= 39.;
            }
            if narrow {
                let mut a = line;
                let gap = (line.height() - 4.) / 2.;
                a.max.y = a.top() + gap;
                palette = Some(a);
                line.min.y += gap + 4.;
            }
            let sw = if narrow {
                line.width()
            } else {
                (line.width() * 0.32).clamp(84., 134.)
            };
            if style_row && sw >= 3. * MIN_CELL + 8. {
                style = Some(Rect::from_min_max(
                    pos2(line.right() - sw, line.top()),
                    line.max,
                ));
                line.max.x -= sw + 6.;
            }
            if !narrow {
                palette = Some(line);
            }
        }
        let panel = [props, extra]
            .into_iter()
            .flatten()
            .fold(main, |r, a| r.union(a));
        Self {
            main,
            panel,
            buttons,
            style,
            extra,
            palette,
            flip,
            above,
            props,
        }
    }
    pub fn contains(&self, p: egui::Pos2) -> bool {
        self.main.contains(p)
            || [self.props, self.extra]
                .into_iter()
                .flatten()
                .any(|r| r.contains(p))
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
                                    assert!(selector_clears_buttons(&b, row));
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
    fn tiny_screen_keeps_text_and_properties() {
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(240., 180.));
        for layout in [Bar::place, Bar::vertical] {
            for side in [Some(true), Some(false)] {
                let b = layout(screen, screen, true, true, side);
                assert!(screen.contains_rect(b.panel));
                assert!(b.extra.unwrap().width() >= 90.);
                assert!(b.style_cells().iter().all(Option::is_some));
                assert!(!b.main.intersects(b.props.unwrap()));
                assert!(!b.extra.unwrap().intersects(b.props.unwrap()));
            }
        }
    }
    #[test]
    fn vertical_rail_stays_visible() {
        for (w, h) in [
            (300., 250.),
            (390., 420.),
            (800., 600.),
            (1024., 720.),
            (1280., 800.),
            (1920., 1080.),
        ] {
            let screen = Rect::from_min_size(pos2(2560., -50.), vec2(w, h));
            for corner in [
                screen.left_top(),
                screen.right_bottom(),
                screen.center(),
                screen.left_bottom(),
                screen.right_top(),
            ] {
                let sel = Rect::from_center_size(corner, vec2(40., 50.));
                for side in [None, Some(true), Some(false)] {
                    let b = Bar::vertical(screen, sel, true, true, side);
                    assert!(screen.contains_rect(b.panel), "{w}x{h} {:?}", b.panel);
                    assert_eq!(
                        b.buttons,
                        Bar::vertical(screen, sel, false, false, side).buttons
                    );
                    assert!(!b.main.intersects(b.props.unwrap()));
                    assert!(!b.main.intersects(b.extra.unwrap()));
                    for (i, r) in b.buttons.iter().enumerate() {
                        assert!(b.main.contains_rect(*r) && b.contains(r.center()));
                        assert!(!b.buttons[..i].iter().any(|a| a.intersects(*r)));
                    }
                }
            }
        }
    }
    #[test]
    fn classic_plus_anchor_and_hitboxes() {
        for w in [390., 723., 724., 814., 1920.] {
            for bottom in [400., 950., 990., 1079.] {
                let screen = Rect::from_min_size(pos2(0., 0.), vec2(w, 1080.));
                let sel = Rect::from_min_max(pos2(10., bottom - 270.), pos2(w - 20., bottom));
                for side in [None, Some(true), Some(false)] {
                    let b = Bar::place(screen, sel, false, false, side);
                    for (style, text) in [(true, false), (true, true), (false, true)] {
                        let a = Bar::place(screen, sel, style, text, side);
                        assert_eq!(a.buttons, b.buttons);
                        assert!(screen.contains_rect(a.panel));
                        assert!(a.buttons.iter().all(|r| a.contains(r.center())));
                        assert!(a.palette.zip(a.style).is_none_or(|(p, s)| !p.intersects(s)));
                        assert!(a.props.zip(a.extra).is_none_or(|(p, s)| !p.intersects(s)));
                    }
                }
            }
        }
    }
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
        // Narrow screens stack colour and width. Keep the text field usable.
        assert!(!shown(150., 350., true), "150x350 with palette");
        // The rotation switch is the 19th command: seven rows at three columns.
        assert!(shown(150., 414., true));
        assert!(!shown(150., 413., true));
        assert!(shown(150., 372., false), "150x372 without palette");
        // 96-133 px: two columns, cells fall below 22 px.
        assert!(!shown(120., 500., false), "120x500 without palette");
        // Compact rows preserve the selector and text field together.
        assert!(shown(300., 205., true), "300x205 with palette");
        // All buttons fit in one row on a wide screen.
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
    fn selector_clears_buttons(b: &Bar, row: Rect) -> bool {
        b.buttons.iter().all(|r| !r.intersects(row))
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
