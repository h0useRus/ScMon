//! The Access page (what programs on this computer get without a token, the tokens issued,
//! a new token) and the consent window for a program's OAuth request.

use eframe::egui::{self, Color32, RichText};
use gob_i18n::I18n;
use sc_ui::{BAD, DialogButton, MUTED, OK, WARN, icon};
use scmon_model::{Level, LocalAccess, SCOPES, ScopeDef, ScopeGroup, TokenRecord, expand, scope};

use super::ScMonApp;
use crate::access::{Approval, Pending, now_unix};

/// Token lifetimes to choose from: label key, days (`None`: never expires).
const LIFETIMES: [(&str, Option<u64>); 4] = [
    ("access-life-30", Some(30)),
    ("access-life-90", Some(90)),
    ("access-life-365", Some(365)),
    ("access-life-never", None),
];
/// 90 days.
const DEFAULT_LIFETIME: usize = 1;

const GROUPS: [(ScopeGroup, &str); 3] = [
    (ScopeGroup::Player, "access-group-player"),
    (ScopeGroup::Vehicle, "access-group-vehicle"),
    (ScopeGroup::Game, "access-group-game"),
];

/// Scopes being chosen: in the token editor every scope, on the consent screen the ones asked.
pub(super) struct ScopeChoice {
    pub name: String,
    /// (scope, on)
    pub scopes: Vec<(&'static ScopeDef, bool)>,
    pub lifetime: usize,
}

impl ScopeChoice {
    fn new(name: String, offered: &[&'static str], level: Level) -> Self {
        let scopes = offered
            .iter()
            .filter_map(|id| scope(id))
            .map(|d| (d, d.level <= level))
            .collect();
        Self {
            name,
            scopes,
            lifetime: DEFAULT_LIFETIME,
        }
    }

    fn chosen(&self) -> Vec<String> {
        self.scopes
            .iter()
            .filter(|(_, on)| *on)
            .map(|(d, _)| d.id.to_string())
            .collect()
    }

    fn approval(&self, fallback_name: &str) -> Approval {
        let name = self.name.trim();
        Approval {
            name: if name.is_empty() { fallback_name } else { name }.to_string(),
            scopes: self.chosen(),
            lifetime: LIFETIMES[self.lifetime]
                .1
                .map(|d| std::time::Duration::from_secs(d * 86_400)),
        }
    }
}

/// The consent screen's request and the player's choice so far.
pub(super) struct Consent {
    pub request: Pending,
    pub choice: ScopeChoice,
}

/// Write scopes in amber, the ones granted only by name (emergency, settings) in red.
fn scope_color(d: &ScopeDef) -> Option<Color32> {
    if d.alone() {
        Some(BAD)
    } else if d.write() {
        Some(WARN)
    } else {
        None
    }
}

pub(super) fn scope_key(id: &str) -> String {
    format!("scope-{}", id.replace('.', "-"))
}

/// The switches by group, in two even columns.
fn scope_switches(i18n: &I18n, ui: &mut egui::Ui, choice: &mut ScopeChoice) {
    for (group, key) in GROUPS {
        if !choice.scopes.iter().any(|(d, _)| d.group == group) {
            continue;
        }
        ui.label(RichText::new(i18n.tr(key)).small().strong().color(MUTED));
        // Two even columns, line by line; a long text wraps in its own.
        let gap = 12.0;
        let width = ((ui.available_width() - gap) / 2.0).floor();
        egui::Grid::new(key)
            .num_columns(2)
            .striped(true)
            .spacing([gap, 4.0])
            .min_col_width(width)
            .max_col_width(width)
            .show(ui, |ui| {
                let own = choice.scopes.iter_mut().filter(|(d, _)| d.group == group);
                for (i, (d, on)) in own.enumerate() {
                    if i > 0 && i % 2 == 0 {
                        ui.end_row();
                    }
                    let mut text = RichText::new(i18n.tr(&scope_key(d.id)));
                    if let Some(c) = scope_color(d) {
                        text = text.color(c);
                    }
                    ui.add(sc_ui::switch(on, text)).on_hover_text(d.id);
                }
                ui.end_row();
            });
        ui.add_space(8.0);
    }
}

impl ScMonApp {
    /// The level buttons and the scope switches, grouped; the switches scroll when the window
    /// is lower than the dialog (`chrome`: the dialog's height without them).
    fn scope_editor(&self, ui: &mut egui::Ui, choice: &mut ScopeChoice, chrome: f32) {
        ui.horizontal(|ui| {
            ui.label(self.tr("access-level"));
            let current = Level::exactly(&choice.chosen()).or_else(|| {
                let offered: Vec<&str> = choice.scopes.iter().map(|(d, _)| d.id).collect();
                // On the consent screen everything asked counts as the top level.
                (choice.scopes.iter().all(|(_, on)| *on)).then(|| Level::covering(&offered))
            });
            for level in Level::ALL {
                let key = match level {
                    Level::Read => "access-level-read",
                    Level::Control => "access-level-control",
                    Level::Full => "access-level-full",
                };
                let selected = current == Some(level);
                let tip = self.tr(&format!("{key}-tip"));
                if ui
                    .selectable_label(selected, self.tr(key))
                    .on_hover_text(tip)
                    .clicked()
                {
                    for (d, on) in &mut choice.scopes {
                        *on = d.level <= level;
                    }
                }
            }
        });
        ui.add_space(6.0);
        let room = (ui.ctx().content_rect().height() - chrome).max(120.0);
        egui::ScrollArea::vertical()
            .max_height(room)
            .auto_shrink([false, true])
            .show(ui, |ui| scope_switches(&self.i18n, ui, choice));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(self.tr("access-lifetime"));
            egui::ComboBox::from_id_salt("lifetime")
                .selected_text(self.tr(LIFETIMES[choice.lifetime].0))
                .show_ui(ui, |ui| {
                    for (i, (key, _)) in LIFETIMES.iter().enumerate() {
                        ui.selectable_value(&mut choice.lifetime, i, self.tr(key));
                    }
                });
        });
    }

    pub(super) fn access_page(&mut self, ui: &mut egui::Ui) {
        self.section(ui, icon::SHIELD_CHECK, "access-title");
        ui.horizontal(|ui| {
            ui.label(self.tr("access-local"));
            let local = self.hub.settings().access.local;
            let name = |l: LocalAccess| match l {
                LocalAccess::Full => "access-local-full",
                LocalAccess::Read => "access-local-read",
                LocalAccess::None => "access-local-none",
            };
            let mut chosen = local;
            egui::ComboBox::from_id_salt("local-access")
                .selected_text(self.tr(name(local)))
                .show_ui(ui, |ui| {
                    for l in [LocalAccess::Full, LocalAccess::Read, LocalAccess::None] {
                        ui.selectable_value(&mut chosen, l, self.tr(name(l)));
                    }
                });
            if chosen != local
                && let Err(e) = crate::update_access(&self.hub, |a| a.local = chosen)
            {
                self.message = Some((e, BAD));
            }
        });
        ui.label(
            RichText::new(self.tr("access-local-help"))
                .small()
                .color(MUTED),
        );
        ui.add_space(12.0);
        let mut on = !self.hub.settings().access.companion_off;
        let label = self.tr("access-companion");
        if ui.add(sc_ui::switch(&mut on, label)).changed()
            && let Err(e) = crate::update_access(&self.hub, |a| a.companion_off = !on)
        {
            self.message = Some((e, BAD));
        }
        ui.label(
            RichText::new(self.tr("access-companion-help"))
                .small()
                .color(MUTED),
        );
        ui.add_space(12.0);

        self.section(ui, icon::KEY, "access-tokens");
        let ready = self.hub.access.ready(&self.hub);
        if !ready {
            ui.label(RichText::new(self.tr("access-no-passphrase")).color(WARN));
            ui.add_space(6.0);
        }
        let key_id = self.hub.access.key_id(&self.hub);
        let tokens = self.hub.settings().access.tokens;
        if tokens.is_empty() {
            ui.label(RichText::new(self.tr("access-none")).color(MUTED));
        } else {
            let mut revoke = None;
            egui::Grid::new("tokens")
                .num_columns(5)
                .spacing([14.0, 6.0])
                .striped(true)
                .show(ui, |ui| {
                    for key in [
                        "access-col-name",
                        "access-col-access",
                        "access-col-expires",
                        "access-col-used",
                    ] {
                        ui.label(RichText::new(self.tr(key)).small().color(MUTED));
                    }
                    ui.label("");
                    ui.end_row();
                    for t in &tokens {
                        self.token_row(ui, t, key_id.as_deref(), &mut revoke);
                        ui.end_row();
                    }
                });
            if let Some(id) = revoke
                && let Err(e) = self.hub.access.revoke(&self.hub, &id)
            {
                self.message = Some((e, BAD));
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let label = format!("{}  {}", icon::PLUS, self.tr("access-new"));
            if ui.add_enabled(ready, egui::Button::new(label)).clicked() {
                let all: Vec<&str> = SCOPES.iter().map(|s| s.id).collect();
                self.token_editor = Some(ScopeChoice::new(String::new(), &all, Level::Read));
            }
            let void = tokens
                .iter()
                .filter(|t| key_id.as_deref().is_some_and(|k| k != t.key_id))
                .count();
            if void > 0
                && ui
                    .button(format!("{}  {}", icon::TRASH, self.tr("access-clear-void")))
                    .clicked()
                && let Some(k) = key_id.clone()
                && let Err(e) =
                    crate::update_access(&self.hub, |a| a.tokens.retain(|t| t.key_id == k))
            {
                self.message = Some((e, BAD));
            }
        });
        ui.add_space(8.0);
        ui.label(RichText::new(self.tr("access-help")).small().color(MUTED));
    }

    fn token_row(
        &self,
        ui: &mut egui::Ui,
        t: &TokenRecord,
        key_id: Option<&str>,
        revoke: &mut Option<String>,
    ) {
        let name = if t.name.is_empty() {
            &t.client
        } else {
            &t.name
        };
        let shown = if t.companion {
            format!("{name} ({})", self.tr("access-auto"))
        } else {
            name.to_string()
        };
        ui.label(shown).on_hover_text(&t.client);
        let level = Level::exactly(&t.scopes).map(|l| match l {
            Level::Read => self.tr("access-level-read"),
            Level::Control => self.tr("access-level-control"),
            Level::Full => self.tr("access-level-full"),
        });
        let named = expand(&t.scopes);
        let text = level.unwrap_or_else(|| {
            self.i18n
                .trf("access-scopes", &[("count", (named.len() as i64).into())])
        });
        let list = named
            .iter()
            .map(|s| self.tr(&scope_key(s)))
            .collect::<Vec<_>>()
            .join("\n");
        ui.label(text).on_hover_text(list);
        let now = now_unix();
        let void = key_id.is_some_and(|k| k != t.key_id);
        let expires = match t.expires_unix {
            _ if void => RichText::new(self.tr("access-void")).color(BAD),
            Some(e) if e <= now => RichText::new(self.tr("access-expired")).color(BAD),
            Some(e) => {
                let days = (e - now + 86_399) / 86_400;
                RichText::new(self.i18n.trf("access-in-days", &[("days", days.into())]))
            }
            None => RichText::new(self.tr("access-life-never")),
        };
        let void_tip = self.tr("access-void-tip");
        let r = ui.label(expires);
        if void {
            r.on_hover_text(void_tip);
        }
        let used = match self.hub.access.last_used(&t.id) {
            Some(at) => {
                let min = (now - at).max(0) / 60;
                RichText::new(self.i18n.trf("access-used-ago", &[("minutes", min.into())]))
                    .color(OK)
            }
            None => RichText::new("—").color(MUTED),
        };
        ui.label(used);
        if sc_ui::icon_button(ui, true, icon::TRASH, &self.tr("access-revoke")).clicked() {
            *revoke = Some(t.id.clone());
        }
    }

    /// The new token's settings, then the token itself (shown once).
    pub(super) fn token_dialogs(&mut self, ctx: &egui::Context) {
        if let Some(token) = self.new_token.clone() {
            let mut close = false;
            let (title, once, copy, done) = (
                self.tr("access-created"),
                self.tr("access-created-once"),
                self.tr("access-copy"),
                self.tr("button-close"),
            );
            sc_ui::modal(ctx, "new-token").show(ctx, |ui| {
                ui.set_width(520.0);
                sc_ui::dialog_title(ui, Some((icon::KEY, Some(sc_ui::ACCENT))), &title);
                ui.label(RichText::new(&once).color(WARN));
                ui.add_space(8.0);
                let mut shown = token.as_str();
                ui.add(
                    egui::TextEdit::multiline(&mut shown)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(f32::INFINITY)
                        .desired_rows(4),
                );
                ui.add_space(8.0);
                let buttons = [
                    DialogButton::primary(format!("{}  {copy}", icon::COPY)),
                    DialogButton::secondary(done.clone()),
                ];
                match sc_ui::dialog_buttons(ui, &buttons) {
                    Some(0) => ui.ctx().copy_text(token.clone()),
                    Some(1) => close = true,
                    _ => {}
                }
            });
            if close {
                self.new_token = None;
            }
            return;
        }
        let Some(mut choice) = self.token_editor.take() else {
            return;
        };
        let mut answer = None;
        let (title, name_label, create, cancel) = (
            self.tr("access-new"),
            self.tr("access-name"),
            self.tr("access-create"),
            self.tr("button-cancel"),
        );
        sc_ui::modal(ctx, "token-editor").show(ctx, |ui| {
            ui.set_width(560.0);
            sc_ui::dialog_title(ui, Some((icon::KEY, Some(sc_ui::ACCENT))), &title);
            ui.horizontal(|ui| {
                ui.label(&name_label);
                ui.add(sc_ui::text_field(&mut choice.name).desired_width(300.0));
            });
            ui.add_space(8.0);
            self.scope_editor(ui, &mut choice, 270.0);
            ui.add_space(12.0);
            let ok = !choice.chosen().is_empty() && !choice.name.trim().is_empty();
            let buttons = [
                DialogButton::primary(create.clone()).enabled(ok),
                DialogButton::secondary(cancel.clone()),
            ];
            answer = sc_ui::dialog_buttons(ui, &buttons);
        });
        match answer {
            Some(0) => {
                let approval = choice.approval("");
                match self.hub.access.issue(&self.hub, "manual", &approval) {
                    Ok((issued, _)) => self.new_token = Some(issued.access_token),
                    Err(e) => self.message = Some((e, BAD)),
                }
            }
            Some(_) => {}
            None => self.token_editor = Some(choice),
        }
    }

    /// A program's request for access: who asks, what for; the player approves (with fewer
    /// scopes if they like) or denies.
    pub(super) fn consent_dialog(&mut self, ctx: &egui::Context) {
        let waiting = self.hub.access.waiting();
        match (&self.consent, waiting) {
            (_, None) => {
                self.consent = None;
                return;
            }
            (Some(c), Some(w)) if c.request.id == w.id => {}
            (_, Some(w)) => {
                let offered = expand(&w.scopes);
                let level = Level::covering(&offered);
                self.consent = Some(Consent {
                    choice: ScopeChoice::new(w.client_name.clone(), &offered, level),
                    request: w,
                });
            }
        }
        let Some(mut consent) = self.consent.take() else {
            return;
        };
        let r = &consent.request;
        let title = self
            .i18n
            .trf("consent-title", &[("name", r.client_name.clone().into())]);
        let from = if r.from.is_loopback() {
            self.tr("consent-from-here")
        } else {
            r.from.to_string()
        };
        let back = r
            .redirect_uri
            .strip_prefix("http://")
            .and_then(|s| s.split('/').next())
            .unwrap_or(&r.redirect_uri)
            .to_string();
        let lines = [
            (self.tr("consent-program"), r.client_id.clone()),
            (self.tr("consent-from"), from),
            (self.tr("consent-back"), back),
        ];
        let (intro, name_label, approve, deny) = (
            self.tr("consent-intro"),
            self.tr("access-name"),
            self.tr("consent-approve"),
            self.tr("consent-deny"),
        );
        let mut answer = None;
        sc_ui::modal(ctx, "consent").show(ctx, |ui| {
            ui.set_width(560.0);
            sc_ui::dialog_title(ui, Some((icon::SHIELD_CHECK, Some(WARN))), &title);
            ui.label(&intro);
            ui.add_space(6.0);
            egui::Grid::new("who-asks")
                .num_columns(2)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    for (k, v) in &lines {
                        ui.label(RichText::new(k).color(MUTED));
                        ui.label(v);
                        ui.end_row();
                    }
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(&name_label);
                ui.add(sc_ui::text_field(&mut consent.choice.name).desired_width(300.0));
            });
            ui.add_space(8.0);
            self.scope_editor(ui, &mut consent.choice, 420.0);
            ui.add_space(12.0);
            let buttons = [
                DialogButton::primary(approve.clone()).enabled(!consent.choice.chosen().is_empty()),
                DialogButton::secondary(deny.clone()),
            ];
            answer = sc_ui::dialog_buttons(ui, &buttons);
        });
        match answer {
            Some(0) => {
                let approval = consent.choice.approval(&consent.request.client_id);
                self.hub.access.decide(&consent.request.id, Some(approval));
                // Approving ScCoPilot lets it renew its token by itself again.
                if consent.request.client_id == scmon_model::COPILOT
                    && self.hub.settings().access.companion_off
                    && let Err(e) = crate::update_access(&self.hub, |a| a.companion_off = false)
                {
                    self.message = Some((e, BAD));
                }
            }
            Some(_) => self.hub.access.decide(&consent.request.id, None),
            None => self.consent = Some(consent),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every key this page names (literals, the levels' tips, the scopes) is in en.ftl.
    #[test]
    fn english_has_every_access_key() {
        let en = crate::LANGUAGES[0].1;
        let defined: std::collections::HashSet<&str> = en
            .lines()
            .filter_map(|l| l.split_once(" ="))
            .map(|(k, _)| k.trim())
            .collect();
        let source = include_str!("access.rs");
        let mut wanted: Vec<String> = source
            .split('"')
            .skip(1)
            .step_by(2)
            .filter(|s| {
                (s.starts_with("access-") || s.starts_with("consent-"))
                    && s.chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            })
            .map(str::to_string)
            .collect();
        for level in ["read", "control", "full"] {
            wanted.push(format!("access-level-{level}-tip"));
        }
        wanted.extend(SCOPES.iter().map(|s| scope_key(s.id)));
        let missing: Vec<&String> = wanted
            .iter()
            .filter(|k| !defined.contains(k.as_str()))
            .collect();
        assert!(missing.is_empty(), "keys missing in en.ftl: {missing:?}");
    }
}
