use super::{SoundApp, buttons_enabled, unicode};
use crate::localization::text;
use serde_json::{Value, json};
use soundcraft_model::{ClipContent, ClipId, Session};
use soundcraft_time::Samples;

#[derive(Debug, Clone)]
pub struct VocalForm {
    ust: String,
    oto: String,
    at: Samples,
    midi: Option<(ClipId, String)>,
    use_midi: bool,
    aliases: String,
}

impl VocalForm {
    pub(super) fn new(s: &Session) -> Self {
        let midi = match s.edit.selected_clips.as_slice() {
            [id] => s.find_clip(*id).and_then(|(_, c)| matches!(c.content, ClipContent::Midi { .. }).then(|| (*id, c.name.clone()))),
            _ => None,
        };
        Self { ust: String::new(), oto: String::new(), at: s.edit.selection.start, use_midi: midi.is_some(), midi, aliases: "la".into() }
    }

    pub(super) fn show(&mut self, app: &mut SoundApp, ui: &mut egui::Ui, enter: bool) -> Option<Value> {
        if let Some((_, name)) = &self.midi {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.use_midi, true, text("Selected MIDI clip"));
                ui.selectable_value(&mut self.use_midi, false, text("UST file"));
            });
            if self.use_midi {
                ui.label(name.as_str());
                let label = text("Syllables");
                ui.label(label);
                crate::widgets::named_text_field(ui.add(egui::TextEdit::singleline(&mut self.aliases).desired_width(350.0)), label);
                ui.label(text("Use one alias for every note or separate the aliases with commas."));
            }
        } else {
            ui.label(text("To sing MIDI instead, select one MIDI clip before opening this dialog."));
        }
        if !self.use_midi {
            vocal_path(app, ui, "UST score", "Browse score…", "vocal.score", &mut self.ust);
            ui.label(text("Each sung note needs a matching sample alias. The score starts at the edit selection."));
        }
        vocal_path(app, ui, "Voicebank (oto.ini)", "Browse bank…", "vocal.voicebank", &mut self.oto);
        let ready = !self.oto.trim().is_empty()
            && if self.use_midi { self.aliases.split(',').all(|a| !a.trim().is_empty()) } else { !self.ust.trim().is_empty() };
        buttons_enabled(ui, "Render", enter, ready).then(|| self.params())
    }

    pub(crate) fn params(&self) -> Value {
        if let Some((id, _)) = &self.midi
            && self.use_midi
        {
            let aliases: Vec<_> = self.aliases.split(',').map(str::trim).collect();
            json!({"clip":id, "aliases":aliases, "oto":self.oto})
        } else {
            json!({"ust":self.ust, "at":self.at, "oto":self.oto})
        }
    }
}

fn vocal_path(app: &mut SoundApp, ui: &mut egui::Ui, label: &str, browse: &str, purpose: &str, path: &mut String) {
    let label = crate::localization::text(label);
    ui.label(label);
    ui.horizontal(|ui| {
        crate::widgets::named_text_field(ui.add(egui::TextEdit::singleline(path).desired_width(350.0)), label);
        if let Some(pick) = &app.services.pick_open
            && ui.button(crate::localization::text(browse)).clicked()
            && let Some(p) = pick(purpose, &[])
        {
            match unicode(&p) {
                Ok(value) => *path = value.to_string(),
                Err(err) => app.ui.status = crate::localization::error_text(&err.to_string()),
            }
        }
    });
}
