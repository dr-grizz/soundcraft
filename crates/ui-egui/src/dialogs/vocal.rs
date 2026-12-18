mod expression;

use super::{SoundApp, buttons_enabled, unicode};
use crate::localization::text;
use crate::widgets::named_text_field;
use serde_json::{Value, json};
use soundcraft_engine::cmd::{self, Syllable};
use soundcraft_model::{ClipContent, ClipId, Session};
use soundcraft_time::Samples;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Input {
    English,
    Expression,
    Aliases,
    Ust,
}

impl Input {
    fn english(self) -> bool {
        matches!(self, Self::English | Self::Expression)
    }
}

#[derive(Debug, Clone)]
pub struct VocalForm {
    ust: String,
    oto: String,
    at: Samples,
    midi: Option<(ClipId, String)>,
    mode: Input,
    aliases: String,
    lyrics: String,
    notes: Result<Vec<String>, String>,
    parts: Result<Vec<Syllable>, String>,
    last_valid: Vec<Syllable>,
    overrides: Vec<String>,
    transition_ms: u32,
    vibrato_cents: u32,
    panel: expression::Panel,
    checked: Option<Result<Value, String>>,
}

impl VocalForm {
    pub(super) fn new(s: &Session, bank: &str) -> Self {
        let id = match s.edit.selected_clips.as_slice() {
            [id] => Some(*id),
            _ => None,
        };
        Self::for_clip(s, id, bank, false)
    }

    pub(super) fn for_clip(s: &Session, id: Option<ClipId>, bank: &str, english: bool) -> Self {
        let midi = id.and_then(|id| s.find_clip(id).and_then(|(_, c)| matches!(c.content, ClipContent::Midi { .. }).then(|| (id, c.name.clone()))));
        let notes = midi
            .as_ref()
            .map(|(id, _)| {
                cmd::vocal_notes(s, *id)
                    .map(|(notes, _)| notes.iter().map(|n| soundcraft_midi::note_name(n.pitch)).collect())
                    .map_err(|e| e.to_string())
            })
            .unwrap_or_else(|| Ok(Vec::new()));
        let saved = id.and_then(|id| cmd::saved_lyrics(s, id));
        let mode = if midi.is_none() {
            Input::Ust
        } else if english || saved.is_some() {
            Input::English
        } else {
            Input::Aliases
        };
        let panel = expression::Panel::new(saved.as_ref().map(|l| l.expression.clone()).unwrap_or_default());
        let vibrato_cents = saved.as_ref().map_or(18, |l| l.vibrato_cents);
        let (lyrics, mut overrides, transition_ms) =
            saved.map(|l| (l.lyrics, l.overrides, l.transition_ms)).unwrap_or_else(|| (String::new(), Vec::new(), cmd::DEFAULT_GLIDE_MS));
        let parts = cmd::pronounce(&lyrics);
        overrides.resize(parts.as_ref().map_or(0, Vec::len), String::new());
        Self {
            ust: String::new(),
            oto: bank.to_owned(),
            at: s.edit.selection.start,
            midi,
            mode,
            aliases: "la".into(),
            lyrics,
            notes,
            last_valid: parts.as_ref().cloned().unwrap_or_default(),
            parts,
            overrides,
            transition_ms,
            vibrato_cents,
            panel,
            checked: None,
        }
    }

    fn source(&mut self, ui: &mut egui::Ui) {
        if let Some((_, name)) = &self.midi {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.mode, Input::English, text("English lyrics"));
                ui.selectable_value(&mut self.mode, Input::Expression, text("Vocal Expression"));
                ui.selectable_value(&mut self.mode, Input::Aliases, text("Sample aliases"));
                ui.selectable_value(&mut self.mode, Input::Ust, text("UST file"));
            });
            if self.mode != Input::Ust && self.mode != Input::Expression {
                ui.strong(name);
            }
        } else {
            ui.label(text("Select a MIDI clip to edit lyrics or sing from the piano roll."));
        }
    }

    fn update_text(&mut self) {
        self.checked = None;
        let next = cmd::pronounce(&self.lyrics);
        // Don't silently attach an alias to a different sound while the line is edited.
        if let Ok(parts) = &next {
            let previous = &self.last_valid;
            self.overrides.resize(parts.len(), String::new());
            for (i, part) in parts.iter().enumerate() {
                if previous.get(i) != Some(part) {
                    self.overrides[i].clear();
                }
            }
            self.last_valid.clone_from(parts);
        }
        self.parts = next;
    }

    fn line(&mut self, ui: &mut egui::Ui) -> bool {
        let label = text("Lyrics");
        ui.label(label);
        let field = egui::TextEdit::multiline(&mut self.lyrics)
            .desired_rows(2)
            .desired_width(f32::INFINITY)
            .hint_text(text("Type one phrase, with + to hold a vowel across another note"));
        if named_text_field(ui.add(field), label).changed() {
            self.update_text();
        }
        ui.label(text("Use + for a held note or brackets for sounds such as [HH AH L OW]."));
        let (parts, notes) = match (&self.parts, &self.notes) {
            (_, Err(e)) | (Err(e), _) => {
                ui.label(crate::localization::error_text(e));
                return false;
            }
            (Ok(parts), Ok(notes)) => (parts, notes),
        };
        let count = crate::localized_format!("{} syllables · {} notes", parts.len(), notes.len());
        ui.horizontal_wrapped(|ui| {
            ui.strong(count);
            if parts.len() != notes.len() {
                ui.label(text("Match the counts to apply or render."));
            }
            if self.overrides.iter().any(|s| !s.is_empty()) && ui.button(text("Reset overrides")).clicked() {
                self.overrides.fill(String::new());
                self.checked = None;
            }
        });
        let ready = parts.len() == notes.len();
        self.rows(ui);
        ready
    }

    fn rows(&mut self, ui: &mut egui::Ui) {
        let (Ok(parts), Ok(notes)) = (&self.parts, &self.notes) else { return };
        let height = ui.text_style_height(&egui::TextStyle::Body).max(22.) + 4.;
        let width = (ui.available_width() - 48.).max(260.);
        let mut dirty = false;
        let cell = |ui: &mut egui::Ui, share: f32, label: &str| {
            ui.add_sized([width * share, height], egui::Label::new(label).truncate().halign(egui::Align::Min));
        };
        ui.horizontal(|ui| {
            for (name, share) in [("Note", 0.14), ("Word", 0.24), ("Sounds", 0.25), ("Override", 0.18), ("Samples", 0.19)] {
                cell(ui, share, text(name));
            }
        });
        let limit = (ui.ctx().content_rect().height() * 0.24).clamp(72., 220.);
        egui::ScrollArea::vertical().max_height(limit).auto_shrink([false, true]).show_rows(ui, height, parts.len().max(notes.len()), |ui, range| {
            for i in range {
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        let pitch = notes.get(i).map_or("—", String::as_str);
                        let number = format!("{}  {pitch}", i + 1);
                        if notes.len() == parts.len() {
                            let button = egui::Button::new(&number).truncate();
                            let link = ui.add_sized([width * 0.14, height], button).on_hover_text(text("Edit this note in Vocal Expression"));
                            if link.clicked() {
                                self.panel.select(i);
                                self.mode = Input::Expression;
                            }
                        } else {
                            cell(ui, 0.14, &number);
                        }
                        let Some(part) = parts.get(i) else {
                            cell(ui, 0.24, text("No syllable"));
                            return;
                        };
                        cell(ui, 0.24, &part.label());
                        cell(ui, 0.25, &part.phones());
                        let name = crate::localized_format!("Override for note {} ({})", i + 1, pitch);
                        let entry = egui::TextEdit::singleline(&mut self.overrides[i]).hint_text(text("Auto")).char_limit(256);
                        dirty |= named_text_field(ui.add_sized([width * 0.18, height], entry), &name).changed();
                        let row = self.checked.as_ref().and_then(|v| v.as_ref().ok()).and_then(|v| v["syllables"].get(i));
                        let samples = row
                            .map(|r| {
                                if let Some(e) = r["error"].as_str() {
                                    return e.to_string();
                                }
                                let label = r["samples"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(" · ");
                                if r["approximate"] == true { format!("≈ {label}") } else { label }
                            })
                            .unwrap_or_else(|| "—".into());
                        cell(ui, 0.19, &samples);
                    })
                });
            }
        });
        if dirty {
            self.checked = None;
        }
    }

    fn bank_check(&mut self, app: &mut SoundApp, ui: &mut egui::Ui, matched: bool) -> bool {
        if ui.add_enabled(matched && !self.oto.trim().is_empty(), egui::Button::new(text("Check voicebank"))).clicked() {
            let result = app.run("vocal.preview", self.params());
            app.ui.status = match &result {
                Ok(v) => bank_summary(v),
                Err(e) => e.clone(),
            };
            self.checked = Some(result);
        }
        match &self.checked {
            None => true,
            Some(Err(e)) => {
                ui.label(e);
                false
            }
            Some(Ok(v)) => {
                ui.label(bank_summary(v));
                if let Some(msg) = v["syllables"].as_array().and_then(|rows| rows.iter().find_map(|r| r["error"].as_str())) {
                    ui.label(msg);
                }
                v["missing"] == 0
            }
        }
    }

    pub(super) fn show(&mut self, app: &mut SoundApp, ui: &mut egui::Ui, enter: bool) -> Option<(String, Value)> {
        ui.set_width((ui.ctx().content_rect().width() - 60.).clamp(350., 590.));
        self.source(ui);
        let mut matched = match self.mode {
            Input::English => self.line(ui),
            Input::Expression => {
                let limit = (ui.ctx().content_rect().height() - 280.).max(160.);
                egui::ScrollArea::vertical()
                    .id_salt("vocal_expression")
                    .max_height(limit)
                    .auto_shrink([false, true])
                    .show(ui, |ui| self.panel.show(ui, &self.notes, &self.parts, &mut self.transition_ms, &mut self.vibrato_cents))
                    .inner
            }
            Input::Aliases => {
                let label = text("Syllables");
                ui.label(label);
                named_text_field(ui.add(egui::TextEdit::singleline(&mut self.aliases).desired_width(f32::INFINITY)), label);
                ui.label(text("Use one alias for every note or separate the aliases with commas."));
                self.aliases.split(',').all(|a| !a.trim().is_empty())
            }
            Input::Ust => {
                vocal_path(app, ui, "UST score", "Browse score…", "vocal.score", &mut self.ust);
                ui.label(text("The score starts at the edit selection. Each lyric must match a sample alias."));
                !self.ust.trim().is_empty()
            }
        };
        if self.mode.english()
            && let Ok(notes) = &self.notes
        {
            matched &= self.panel.check_notes(ui, notes.len());
        }
        if self.mode != Input::Expression {
            phrasing(ui, &mut self.transition_ms, (self.mode == Input::English).then_some(&mut self.vibrato_cents));
        }
        let previous = self.oto.clone();
        vocal_path(app, ui, "Voicebank (oto.ini)", "Browse bank…", "vocal.voicebank", &mut self.oto);
        if previous != self.oto {
            self.checked = None;
        }
        let mut apply = false;
        let mut available = true;
        if self.mode.english() {
            ui.horizontal_wrapped(|ui| {
                let clear =
                    self.lyrics.trim().is_empty() && self.midi.as_ref().is_some_and(|(id, _)| cmd::saved_lyrics(app.engine.session(), *id).is_some());
                let label = if clear {
                    "Clear lyrics"
                } else if self.mode == Input::Expression {
                    "Apply expression"
                } else {
                    "Apply lyrics"
                };
                apply = ui.add_enabled(matched || clear, egui::Button::new(text(label))).clicked();
                available = self.bank_check(app, ui, matched);
            });
        }
        let enter = enter && !(self.mode.english() && ui.ctx().text_edit_focused());
        let render = buttons_enabled(ui, "Render", enter, matched && available && !self.oto.trim().is_empty());
        if !apply && !render {
            return None;
        }
        app.dialogs.voicebank.clone_from(&self.oto);
        let mut params = self.params();
        if apply {
            if let Some(p) = params.as_object_mut() {
                p.remove("oto");
            }
            Some(("vocal.lyrics".into(), params))
        } else {
            Some(("vocal.render".into(), params))
        }
    }

    pub(crate) fn params(&self) -> Value {
        let mut p = match (&self.midi, self.mode) {
            (Some((id, _)), Input::English | Input::Expression) => {
                json!({"clip":id,"lyrics":self.lyrics,"overrides":self.overrides,"vibrato_cents":self.vibrato_cents,"expression":self.panel.data})
            }
            (Some((id, _)), Input::Aliases) => json!({"clip":id,"aliases":self.aliases.split(',').map(str::trim).collect::<Vec<_>>()}),
            _ => json!({"ust":self.ust,"at":self.at}),
        };
        p["oto"] = json!(self.oto);
        p["transition_ms"] = json!(self.transition_ms);
        p
    }
}

fn phrasing(ui: &mut egui::Ui, glide: &mut u32, vibrato: Option<&mut u32>) {
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::Slider::new(glide, 0..=160).text(text("Pitch glide")).suffix(" ms"));
        if let Some(v) = vibrato {
            ui.add(egui::Slider::new(v, 0..=60).text(text("Clip vibrato")).suffix(text(" cents")))
                .on_hover_text(text("Automatic vibrato on sustained notes without an override."));
        }
    });
}

fn bank_summary(v: &Value) -> String {
    crate::localized_format!("{} missing · {} approximated (≈)", v["missing"].to_string(), v["approximated"].to_string())
}

fn vocal_path(app: &mut SoundApp, ui: &mut egui::Ui, label: &str, browse: &str, purpose: &str, path: &mut String) {
    let label = crate::localization::text(label);
    ui.label(label);
    ui.horizontal(|ui| {
        crate::widgets::named_text_field(ui.add(egui::TextEdit::singleline(path).desired_width((ui.available_width() - 140.).max(130.))), label);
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
