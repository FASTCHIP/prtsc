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
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Cmd {
    Use(Tool),
    Color,
    Undo,
    Save,
    Copy,
    Print,
    Close,
}
use Cmd::*;
use Tool::*;
pub const BUTTONS: [(Cmd, &str, &str); 15] = [
    (Use(Move), "", "V"),
    (Use(Pen), "edit_pencil", "P"),
    (Use(Line), "edit_line", "L"),
    (Use(Arrow), "edit_arrow", "A"),
    (Use(Rect), "edit_rect", "R"),
    (Use(Circle), "edit_circle", "O"),
    (Use(Marker), "edit_marker", "M"),
    (Use(Text), "edit_text", "T"),
    (Use(Blur), "edit_blur", "B"),
    (Color, "edit_color", ""),
    (Undo, "edit_undo", "Ctrl+Z"),
    (Copy, "copy", "Ctrl+C"),
    (Save, "save", "Ctrl+S"),
    (Print, "print", "Ctrl+P"),
    (Close, "cancel", "Esc"),
];
pub const ACCENT: C = C::from_rgb(92, 205, 255);
pub const PANEL: C = C::from_rgb(29, 34, 44);
pub const GLYPH: C = C::from_rgb(238, 242, 250);
pub const SELECT: C = C::from_rgb(20, 73, 101);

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
        Color => {
            p.circle_filled(r.center(), 8., ink);
            p.circle_stroke(r.center(), 8.5, Stroke::new(1_f32, GLYPH));
        }
        Undo => {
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
    resp.on_hover_text(tip).clicked() && enabled
}

/// One source of truth for painting and hit testing, including narrow displays.
pub struct Bar {
    pub panel: Rect,
    pub buttons: [Rect; 15],
    pub extra: Rect,
}
impl Bar {
    pub fn layout(screen: Rect, sel: Rect, extra: bool) -> Self {
        let cols = if screen.width() >= 612. {
            15
        } else if screen.width() >= 330. {
            8
        } else {
            5
        };
        let rows = 15_usize.div_ceil(cols);
        let w = cols as f32 * 38. + if cols == 15 { 32. } else { 12. };
        let h = 12. + 38. * rows as f32 + if extra { 42. } else { 0. };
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
            let dx = if cols == 15 {
                [1, 9, 11, 14].iter().filter(|&&j| i >= j).count() as f32 * 5.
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
        let extra = Rect::from_min_size(panel.left_bottom() + vec2(8., -45.), vec2(w - 16., 36.));
        Self {
            panel,
            buttons,
            extra,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn buttons_visible_touching_any_edge() {
        for w in [300., 390., 568., 612., 1280., 2560.] {
            let screen = Rect::from_min_size(pos2(55., 30.), vec2(w, 350.));
            for corner in [
                screen.left_top(),
                screen.right_bottom(),
                screen.center(),
                screen.left_bottom(),
                screen.right_top(),
            ] {
                for extra in [true, false] {
                    let b = Bar::layout(
                        screen,
                        Rect::from_center_size(corner, vec2(40., 50.)),
                        extra,
                    );
                    assert!(screen.contains_rect(b.panel));
                    for (i, r) in b.buttons.iter().enumerate() {
                        assert!(r.width() >= 32. && r.height() >= 32. && b.panel.contains_rect(*r));
                        assert!(!b.buttons[..i].iter().any(|a| a.intersects(*r)));
                        if extra {
                            assert!(!b.extra.intersects(*r));
                        }
                    }
                }
            }
        }
    }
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
