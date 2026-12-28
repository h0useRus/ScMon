//! The Updates and About pages, centered as in the other Gobloon apps.

use eframe::egui::{self, Color32, RichText, Vec2};
use sc_ui::{ACCENT, MUTED, WARN, icon};
use scmon_model::UpdateChannel;

use super::{DONATE_URL, REPO_URL, ScMonApp, new_issue_url};

const SITE_URL: &str = "https://h0userus.github.io/scmon-site/";
/// The author's name is not translated.
const AUTHOR: &str = "h0use";
/// Where the "Made by the Community" logo leads.
const RSI_URL: &str = "https://robertsspaceindustries.com";
/// CIG's "Made by the Community" logo (RSI fan kit, see assets/icon/README.md), made small by
/// hand from assets/icon/MadeByTheCommunity_Black.png.
const COMMUNITY_LOGO: &[u8] = include_bytes!("../../assets/made-by-the-community.png");
const EMBLEM: &[u8] = include_bytes!("../../../../assets/icon/emblem.png");
/// The emblem's side on the page.
const EMBLEM_SIZE: f32 = 80.0;

/// The pictures of the pages, made when first shown.
#[derive(Default)]
pub(super) struct Logos {
    emblem: Option<egui::TextureHandle>,
    community: Option<egui::TextureHandle>,
}

fn texture<'a>(
    slot: &'a mut Option<egui::TextureHandle>,
    ctx: &egui::Context,
    name: &str,
    png: &[u8],
    side: Option<u32>,
) -> &'a egui::TextureHandle {
    slot.get_or_insert_with(|| {
        let mut img = image::load_from_memory(png).expect("embedded logo is a valid PNG");
        // Made small well: the graphics card alone would skip pixels.
        if let Some(side) = side {
            img = img.resize(side, side, image::imageops::FilterType::Lanczos3);
        }
        let img = img.to_rgba8();
        let size = [img.width() as usize, img.height() as usize];
        let pixels = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
        ctx.load_texture(name, pixels, egui::TextureOptions::LINEAR)
    })
}

impl ScMonApp {
    /// The emblem, the name and the version; alpha builds (x.y.z-alpha.n) are marked.
    fn title(&mut self, ui: &mut egui::Ui) {
        let side = (EMBLEM_SIZE * ui.ctx().pixels_per_point()).round() as u32;
        let emblem = texture(
            &mut self.logos.emblem,
            ui.ctx(),
            "emblem",
            EMBLEM,
            Some(side),
        );
        ui.add(egui::Image::new((emblem.id(), Vec2::splat(EMBLEM_SIZE))));
        ui.add_space(sc_ui::SPACE_S);
        ui.label(RichText::new("ScMon").size(24.0).strong());
        let (text, color) = if crate::VERSION.contains('-') {
            let alpha = self.tr("about-alpha");
            (format!("v{}  ·  {alpha}", crate::VERSION), WARN)
        } else {
            (format!("v{}", crate::VERSION), ACCENT)
        };
        // A button that does nothing: frames stretch to the whole width here.
        ui.add(
            egui::Button::new(RichText::new(text).small().strong())
                .fill(color.gamma_multiply(0.18))
                .stroke(egui::Stroke::NONE)
                .corner_radius(10)
                .sense(egui::Sense::hover()),
        );
    }

    /// Which builds, where the check stands and its button. Its settings apply at once.
    pub(super) fn updates_page(&mut self, ui: &mut egui::Ui) {
        ui.add_space(sc_ui::SPACE_S);
        ui.vertical_centered(|ui| {
            self.title(ui);
            ui.add_space(sc_ui::SPACE_M);
            let saved = self.hub.settings().general;
            let choices = [
                (UpdateChannel::Release, "update-channel-release"),
                (UpdateChannel::Alpha, "update-channel-alpha"),
            ];
            let current = choices
                .iter()
                .find(|(c, _)| *c == saved.update_channel)
                .map_or(String::new(), |(_, k)| self.tr(k));
            let mut channel = saved.update_channel;
            egui::ComboBox::from_id_salt("update-channel")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for (c, key) in choices {
                        ui.selectable_value(&mut channel, c, self.tr(key))
                            .on_hover_text(self.tr(&format!("{key}-tip")));
                    }
                })
                .response
                .on_hover_text(self.tr("update-channel-tip"));
            if channel != saved.update_channel {
                self.save_now(|s| s.general.update_channel = channel);
                // What the last check found was for the other channel.
                self.updater.forget();
            }
            ui.add_space(sc_ui::SPACE_S);
            self.updater.ui(ui, &self.i18n, channel);
            if !crate::update::enabled() {
                ui.label(RichText::new(self.tr("update-debug")).small().color(MUTED));
            }
            ui.add_space(sc_ui::SPACE_M);
            let mut on_start = saved.check_updates;
            let label = self.tr("update-on-start");
            if ui.add(sc_ui::switch(&mut on_start, label)).changed() {
                self.save_now(|s| s.general.check_updates = on_start);
            }
        });
    }

    pub(super) fn about_page(&mut self, ui: &mut egui::Ui) {
        ui.add_space(sc_ui::SPACE_S);
        ui.vertical_centered(|ui| {
            self.title(ui);
            ui.add_space(sc_ui::SPACE_M);
            ui.label(RichText::new(self.tr("about-text")).size(14.0));
            ui.add_space(sc_ui::SPACE_XS);
            let by = self.i18n.trf("about-created", &[("name", AUTHOR.into())]);
            ui.label(RichText::new(by).color(MUTED));

            ui.add_space(sc_ui::SPACE_M);
            // Support: the one accented call to action.
            let support = egui::Button::new(
                RichText::new(format!("{}  {}", icon::HEART, self.tr("about-support")))
                    .size(15.0)
                    .color(Color32::WHITE),
            )
            .fill(ACCENT.gamma_multiply(0.45))
            .stroke(egui::Stroke::new(1.0, ACCENT))
            .corner_radius(sc_ui::RADIUS)
            .min_size(Vec2::new(220.0, 36.0));
            if ui
                .add(support)
                .on_hover_text(self.tr("about-support-tip"))
                .clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab(DONATE_URL));
            }
            ui.add_space(sc_ui::SPACE_M);
            self.links(ui);

            ui.add_space(sc_ui::SPACE_M);
            let logo = texture(
                &mut self.logos.community,
                ui.ctx(),
                "community-logo",
                COMMUNITY_LOGO,
                None,
            );
            let logo = egui::Image::new((logo.id(), Vec2::splat(88.0))).sense(egui::Sense::click());
            if ui
                .add(logo)
                .on_hover_text(self.tr("about-community-tip"))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab(RSI_URL));
            }
            ui.add_space(sc_ui::SPACE_S);
            ui.separator();
            ui.add_space(sc_ui::SPACE_XS);
            ui.label(RichText::new(self.tr("about-license")).small().color(MUTED));
        });
    }

    /// Website, source, a new issue and the releases: one centered row when it fits, else two.
    fn links(&self, ui: &mut egui::Ui) {
        let links = [
            (icon::GLOBE, "about-website", SITE_URL.to_string()),
            (icon::GITHUB_LOGO, "about-source", REPO_URL.to_string()),
            (icon::BUG, "about-bug", new_issue_url()),
            (
                icon::DOWNLOAD_SIMPLE,
                "about-releases",
                format!("{REPO_URL}/releases"),
            ),
        ]
        .map(|(glyph, key, url)| (format!("{glyph}  {}", self.tr(key)), key, url));
        let gap = sc_ui::SPACE_M;
        let width = |row: &[(String, &str, String)], ui: &egui::Ui| -> f32 {
            let font = egui::TextStyle::Body.resolve(ui.style());
            let text = |t: &String| {
                ui.fonts_mut(|f| f.layout_no_wrap(t.clone(), font.clone(), ACCENT).size().x)
            };
            row.iter().map(|(t, ..)| text(t) + gap).sum::<f32>() - gap
        };
        let rows = if width(&links, ui) <= ui.available_width() {
            vec![&links[..]]
        } else {
            vec![&links[..2], &links[2..]]
        };
        for row in rows {
            let space = (ui.available_width() - width(row, ui)) / 2.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(space.max(0.0));
                for (text, key, url) in row {
                    let link = ui.hyperlink_to(text, url);
                    if *key == "about-bug" {
                        link.on_hover_text(self.tr("about-bug-tip"));
                    }
                    ui.add_space(gap);
                }
            });
        }
    }
}
