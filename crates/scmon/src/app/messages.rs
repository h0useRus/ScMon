//! The Messages page: the voice, then every message with where it begins, its switches and a
//! try-out. What finds them is in [`crate::messages`].

use eframe::egui::{self, RichText};
use sc_ui::icon;
use scmon_model::{ActiveMessage, Message, Switches, Units, Voice};

use super::{MUTED, ScMonApp};

impl ScMonApp {
    pub(super) fn messages_page(&mut self, ui: &mut egui::Ui) {
        let sound = sc_voice::SOUND;
        self.section(ui, icon::SPEAKER_HIGH, "message-voice-title");
        if sound {
            let label = self.tr("message-sound");
            ui.add(sc_ui::switch(&mut self.draft.messages.sound, label));
            self.help(ui, "message-sound-help");
            ui.add_space(4.0);
        }
        let label = self.tr("message-devices");
        ui.add(sc_ui::switch(&mut self.draft.messages.devices, label));
        self.help(ui, "message-devices-help");
        ui.add_space(4.0);
        {
            ui.horizontal(|ui| {
                ui.label(self.tr("message-voice"));
                let female = self.tr("message-voice-female");
                let male = self.tr("message-voice-male");
                let voice = &mut self.draft.messages.voice;
                egui::ComboBox::from_id_salt("voice")
                    .selected_text(match voice {
                        Voice::Female => &female,
                        Voice::Male => &male,
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(voice, Voice::Female, &female);
                        ui.selectable_value(voice, Voice::Male, &male);
                    });
                let text = format!("{}  {}", icon::PLAY, self.tr("message-voice-alien"));
                if sound
                    && ui
                        .button(text)
                        .on_hover_text(self.tr("message-voice-alien-tip"))
                        .clicked()
                {
                    let how = &self.draft.messages;
                    self.hub.messages.say(Message::HullLow, how, true);
                }
            });
            if sound {
                ui.horizontal(|ui| {
                    ui.label(self.tr("message-volume"));
                    sc_ui::slider(ui, &mut self.draft.messages.volume, 0..=100, 5.0, " %");
                    if ui
                        .button(icon::PLAY)
                        .on_hover_text(self.tr("message-volume-tip"))
                        .clicked()
                    {
                        let how = &self.draft.messages;
                        self.hub.messages.say(Message::HullLow, how, false);
                    }
                });
                self.help(ui, "message-volume-help");
            }
        }
        self.section(ui, icon::WARNING, "message-title");
        self.help(ui, "message-help");
        ui.add_space(6.0);
        egui::Grid::new("messages")
            .num_columns(5)
            .spacing([18.0, 8.0])
            .show(ui, |ui| {
                for key in [
                    "message-name",
                    "message-threshold",
                    "message-show",
                    "message-voice",
                    "message-test",
                ] {
                    ui.label(RichText::new(self.tr(key)).small().color(MUTED));
                }
                ui.end_row();
                for (group, list) in Message::GROUPS {
                    let title = self.tr(&format!("message-group-{group}"));
                    ui.label(RichText::new(title).strong());
                    ui.end_row();
                    for m in list {
                        self.message_row(ui, *m);
                        ui.end_row();
                    }
                }
            });
    }

    fn message_row(&mut self, ui: &mut egui::Ui, m: Message) {
        let about = self.tr(&format!("message-{}", m.id().replace('_', "-")));
        let color = sc_ui::message_color(&ActiveMessage::new(m));
        ui.label(RichText::new(m.label()).color(color))
            .on_hover_text(about);
        let before = self.draft.messages.switches(m);
        let mut on = before;
        self.threshold_field(ui, m, &mut on);
        ui.add(sc_ui::switch(&mut on.show, ""));
        let spoken = self.draft.messages.sound || self.draft.messages.devices;
        ui.add_enabled(on.show && spoken, sc_ui::switch(&mut on.voice, ""));
        if on != before {
            self.draft.messages.list.insert(m.id().into(), on);
        }
        if ui
            .button(icon::PLAY)
            .on_hover_text(self.tr("message-test-tip"))
            .clicked()
        {
            self.hub.messages.try_out(m, &self.draft.messages);
        }
    }

    /// Where a message begins; nothing for one without a value. The low one of a pair stays
    /// above the critical one.
    fn threshold_field(&self, ui: &mut egui::Ui, m: Message, on: &mut Switches) {
        let Some(t) = m.threshold() else {
            ui.label("");
            return;
        };
        let other = |m| self.draft.messages.threshold(m);
        let worse = Message::ALL.into_iter().find(|c| c.milder() == Some(m));
        let min = worse.map_or(t.min, |c| other(c) + t.step);
        let max = m.milder().map_or(t.max, |low| other(low) - t.step);
        // Kept in metres whatever is shown; a round step in feet is about as large.
        let feet = t.unit == " m" && self.draft.general.units == Units::Imperial;
        let (k, step, unit) = if feet {
            (Units::Imperial.height().0, (t.step / 5.0) * 10.0, " ft")
        } else {
            (1.0, t.step, t.unit)
        };
        let mut value = other(m) * k;
        let field = sc_ui::Spin::new(&mut value)
            .range(min * k..=max.max(min) * k)
            .step(step)
            .decimals(0)
            .suffix(unit)
            .width(86.0);
        if ui.add(field).changed() {
            let value = value / k;
            on.threshold = Some(value).filter(|v| (v - t.default).abs() > 0.4);
        }
    }
}
