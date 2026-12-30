//! The About page, as in the other Gobloon apps: logo, version, updates with their channel,
//! support and links.

use eframe::egui::{self, Color32, RichText, Vec2};
use sc_ui::{ACCENT, MUTED, WARN, icon};
use scmon_model::UpdateChannel;

use super::{DONATE_URL, REPO_URL, ScMonApp, new_issue_url};

const SITE_URL: &str = "https://h0userus.github.io/scmon-site/";
/// The author's name is not translated.
const AUTHOR: &str = "Den McConan";
/// Where the author's name and the "Made by the Community" logo lead: the game's site with the
/// author's referral code (their tooltips say so).
const RSI_URL: &str = "https://www.robertsspaceindustries.com/enlist?referral=STAR-YHV2-4J7R";
/// CIG's "Made by the Community" logo (RSI fan kit, see assets/icon/README.md), made small by
/// hand from assets/icon/MadeByTheCommunity_Black.png.
const COMMUNITY_LOGO: &[u8] = include_bytes!("../../assets/made-by-the-community.png");
/// The logo's side on the page.
const LOGO_SIZE: f32 = 96.0;

/// The logo, made when first shown.
#[derive(Default)]
pub(super) struct Logo(Option<egui::TextureHandle>);

impl Logo {
    fn texture(&mut self, ctx: &egui::Context) -> &egui::TextureHandle {
        self.0.get_or_insert_with(|| {
            let img = image::load_from_memory(COMMUNITY_LOGO)
                .expect("embedded logo is a valid PNG")
                .to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            let pixels = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
            ctx.load_texture("community-logo", pixels, egui::TextureOptions::LINEAR)
        })
    }
}

impl ScMonApp {
    /// The logo, the name and the version; alpha builds (x.y.z-alpha.n) are marked.
    fn title(&mut self, ui: &mut egui::Ui) {
        let logo = self.logo.texture(ui.ctx()).id();
        let logo = egui::Image::new((logo, Vec2::splat(LOGO_SIZE))).sense(egui::Sense::click());
        if ui
            .add(logo)
            .on_hover_ui(|ui| {
                ui.label(self.tr("about-community-tip"));
                ui.label(self.tr("about-referral-tip"));
            })
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(RSI_URL));
        }
        ui.add_space(sc_ui::SPACE_S);
        ui.label(RichText::new(crate::APP_NAME).size(24.0).strong());
        ui.label(RichText::new(self.tr("about-for")).color(sc_ui::MUTED));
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

    /// Which builds (applies at once), where the check stands and its button.
    fn updates(&mut self, ui: &mut egui::Ui) {
        let saved = self.hub.settings().general.update_channel;
        let choices = [
            (UpdateChannel::Release, "update-channel-release"),
            (UpdateChannel::Alpha, "update-channel-alpha"),
        ];
        let current = choices
            .iter()
            .find(|(c, _)| *c == saved)
            .map_or(String::new(), |(_, k)| self.tr(k));
        let mut channel = saved;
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
        if channel != saved {
            self.save_now(|s| s.general.update_channel = channel);
            // What the last check found was for the other channel.
            self.updater.forget();
        }
        ui.add_space(sc_ui::SPACE_S);
        self.updater.ui(ui, &self.i18n, channel);
        if !crate::update::enabled() {
            ui.label(RichText::new(self.tr("update-debug")).small().color(MUTED));
        }
    }

    pub(super) fn about_page(&mut self, ui: &mut egui::Ui) {
        ui.add_space(sc_ui::SPACE_S);
        ui.vertical_centered(|ui| {
            self.title(ui);
            ui.add_space(sc_ui::SPACE_S);
            self.updates(ui);

            ui.add_space(sc_ui::SPACE_M);
            ui.label(RichText::new(self.tr("about-text")).size(14.0));
            ui.add_space(sc_ui::SPACE_XS);
            let by = self.i18n.trf("about-created", &[("name", AUTHOR.into())]);
            ui.hyperlink_to(by, RSI_URL)
                .on_hover_text(self.tr("about-referral-tip"));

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
            ui.separator();
            ui.add_space(sc_ui::SPACE_XS);
            for key in [
                "about-license",
                "about-ships",
                "about-scan-license",
                "about-font-license",
            ] {
                ui.label(RichText::new(self.tr(key)).small().color(MUTED));
            }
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
