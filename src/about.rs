//! Local information only: the project address is selectable text, not a web view.
use crate::{config::Config, i18n::Locale, ui};
use egui::{self, RichText, ViewportCommand};

pub fn title(l: &Locale) -> &'static str {
    l.tr("О программе", "About")
}

struct About {
    locale: Locale,
    logo: egui::TextureHandle,
}

pub fn logo(ctx: &egui::Context) -> egui::TextureHandle {
    let icon = ui::icon();
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [icon.width as usize, icon.height as usize],
        &icon.rgba,
    );
    ctx.load_texture("prtsc-logo", image, egui::TextureOptions::LINEAR)
}

pub fn contents(u: &mut egui::Ui, l: &Locale, logo: &egui::TextureHandle) {
    u.horizontal(|u| {
        u.image((logo.id(), egui::vec2(64., 64.)));
        u.add_space(6.);
        u.vertical(|u| {
            u.heading(env!("CARGO_PKG_NAME"));
            u.label(format!(
                "{} {}",
                l.tr("Версия", "Version"),
                env!("CARGO_PKG_VERSION")
            ));
        });
    });
    u.add_space(6.);
    u.label(l.tr(
        "Захват экрана и разметка снимков. Без загрузки на сервер и телеметрии.",
        "Capture and annotate screenshots locally. No uploads or telemetry.",
    ));
    u.add_space(5.);
    u.separator();
    u.label(format!(
        "{}: {}  ·  {}: {}",
        l.tr("Автор", "Author"),
        env!("CARGO_PKG_AUTHORS"),
        l.tr("Лицензия", "License"),
        env!("CARGO_PKG_LICENSE")
    ));
    let url = env!("CARGO_PKG_REPOSITORY");
    u.horizontal_wrapped(|u| {
        u.add(egui::Label::new(RichText::new(url).strong()).selectable(true));
        if u.button(l.tr("Копировать адрес", "Copy address")).clicked() {
            u.ctx().copy_text(url.to_owned());
        }
    });
}

impl eframe::App for About {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let l = &self.locale;
        let panel = egui::Frame::NONE
            .fill(ctx.style().visuals.panel_fill)
            .inner_margin(18);
        egui::TopBottomPanel::bottom("close")
            .frame(panel)
            .show(ctx, |u| {
                u.with_layout(egui::Layout::right_to_left(egui::Align::Center), |u| {
                    if u.add_sized([110., 34.], egui::Button::new(l.tr("Закрыть", "Close")))
                        .clicked()
                        || ctx.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                });
            });
        egui::CentralPanel::default().frame(panel).show(ctx, |u| {
            egui::ScrollArea::vertical().show(u, |u| contents(u, l, &self.logo));
        });
    }
}

pub fn run(cfg: Config, l: Locale) -> Result<(), String> {
    let caption = format!("prtsc — {}", title(&l));
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(ui::icon())
            .with_inner_size([500., 360.])
            .with_min_inner_size([340., 270.]),
        ..Default::default()
    };
    eframe::run_native(
        &caption,
        opts,
        Box::new(move |cc| {
            ui::install(&cc.egui_ctx, &cfg);
            Ok(Box::new(About {
                locale: l,
                logo: logo(&cc.egui_ctx),
            }))
        }),
    )
    .map_err(|e| e.to_string())
}
