//! Clip defaults and a sparse set of per-note edits. Only Apply or Render
//! commits this draft, together with the lyrics in one undo step.
mod curve;

use crate::localization::text;
use crate::widgets::checkbox;
use egui::{Button, Slider, Ui};
use soundcraft_engine::cmd::{Expression, NoteExpression, NoteVibrato, Syllable, Tone};
use soundcraft_midi::note_name;

#[derive(Clone, Debug)]
pub(super) struct Panel {
    pub data: Expression,
    index: usize,
    point: usize,
}

impl Panel {
    pub fn new(data: Expression) -> Self {
        Self { data, index: 0, point: 0 }
    }

    pub fn select(&mut self, index: usize) {
        self.index = index;
        self.point = 0;
    }

    pub fn check_notes(&mut self, ui: &mut Ui, notes: &[u8]) -> bool {
        if let Err(err) = notes.iter().try_for_each(|&p| self.data.sung_pitch(p).map(|_| ())) {
            let label = ui.label(text(err));
            ui.ctx().accesskit_node_builder(label.id, |node| node.set_live(egui::accesskit::Live::Polite));
            return false;
        }
        let count = notes.len();
        if self.data.notes.keys().next_back().is_none_or(|&n| n <= count) {
            return true;
        }
        ui.label(text("Some edited notes no longer exist. Cancel to revise the MIDI or remove their settings."));
        if ui.button(text("Remove missing note settings")).clicked() {
            self.data.notes.retain(|n, _| *n <= count);
        }
        false
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        notes: &Result<Vec<u8>, String>,
        parts: &Result<Vec<Syllable>, String>,
        glide: &mut u32,
        depth: &mut u32,
    ) -> bool {
        let (Ok(notes), Ok(parts)) = (notes, parts) else {
            ui.label(text("Enter a valid line in English lyrics to edit its expression."));
            return false;
        };
        if notes.is_empty() || notes.len() != parts.len() {
            ui.label(text("Match the words to the MIDI notes in English lyrics first."));
            return false;
        }
        ui.spacing_mut().item_spacing = egui::vec2(8., 6.);
        const DARK_FORMANT: f32 = -2.5;
        ui.horizontal_wrapped(|ui| {
            ui.strong(text("Clip settings"));
            if ui
                .button(text("Darker in original key"))
                .on_hover_text(text(
                    "Set Vocal register to 0 and Formant to −2.5 st for the clip and every note override. Keep breathiness, bends and vibrato.",
                ))
                .clicked()
            {
                self.data.register = 0;
                self.data.tone.formant = DARK_FORMANT;
                for tone in self.data.notes.values_mut().filter_map(|note| note.tone.as_mut()) {
                    tone.formant = DARK_FORMANT;
                }
            }
            if ui.small_button(text("Reset tone")).clicked() {
                self.data.tone = Tone::default();
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(Slider::new(&mut self.data.register, -12..=12).suffix(text(" st")).text(text("Vocal register")))
                .on_hover_text(text("Transpose the voice in semitones. The MIDI clip and accompaniment stay unchanged."));
            if ui.button(text("Original pitch")).clicked() {
                self.data.register = 0;
            }
            if let (Some(&lo), Some(&hi)) = (notes.iter().min(), notes.iter().max())
                && let (Ok(a), Ok(b)) = (self.data.sung_pitch(lo), self.data.sung_pitch(hi))
            {
                let line = ui.label(crate::localized_format!("Sung range {}–{}", note_name(a), note_name(b)));
                ui.ctx().accesskit_node_builder(line.id, |node| node.set_live(egui::accesskit::Live::Polite));
            }
        });
        tone_controls(ui, &mut self.data.tone, false);
        let dark = self.data.register == 0
            && self.data.tone.formant == DARK_FORMANT
            && self.data.notes.values().all(|note| note.tone.is_none_or(|t| t.formant == DARK_FORMANT));
        let description = ui.label(if dark {
            text("Original key · Formant −2.5 st on all notes")
        } else {
            text("To darken the voice in the same key, lower Formant and keep Vocal register at 0.")
        });
        ui.ctx().accesskit_node_builder(description.id, |node| node.set_live(egui::accesskit::Live::Polite));
        super::phrasing(ui, glide, Some(depth));
        ui.separator();
        self.select_note(ui, notes, parts);
        let number = self.index + 1;
        let mut edit = self.data.notes.get(&number).copied().unwrap_or_default();
        ui.push_id(number, |ui| {
            curve::editor(ui, &mut edit, &mut self.point);
            note_controls(ui, &mut edit, self.data.tone, *depth);
        });
        if edit == NoteExpression::default() {
            self.data.notes.remove(&number);
        } else {
            self.data.notes.insert(number, edit);
        }
        ui.separator();
        true
    }

    fn select_note(&mut self, ui: &mut Ui, notes: &[u8], parts: &[Syllable]) {
        self.index = self.index.min(notes.len() - 1);
        let prev = self.index;
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(self.index > 0, Button::new(text("Previous note"))).clicked() {
                self.index -= 1;
            }
            let label = |i: usize| {
                let mark = if self.data.notes.contains_key(&(i + 1)) { " •" } else { "" };
                let mut label = parts[i].label();
                if label.chars().count() > 18 {
                    label = label.chars().take(17).collect();
                    label.push('…');
                }
                format!("{}   {}    {}{}", i + 1, note_name(notes[i]), label, mark)
            };
            egui::ComboBox::from_label(text("Note")).width(210.).selected_text(label(self.index)).show_ui(ui, |ui| {
                for i in 0..notes.len() {
                    let row = ui.selectable_value(&mut self.index, i, label(i));
                    if i == self.index && ui.is_sizing_pass() {
                        row.scroll_to_me(Some(egui::Align::Center));
                    }
                }
            });
            if ui.add_enabled(self.index + 1 < notes.len(), Button::new(text("Next note"))).clicked() {
                self.index += 1;
            }
            if ui.add_enabled(self.data.notes.contains_key(&(self.index + 1)), Button::new(text("Reset note"))).clicked() {
                self.data.notes.remove(&(self.index + 1));
            }
        });
        let midi = notes[self.index];
        let pitch = match self.data.sung_pitch(midi) {
            Ok(p) if p != midi => crate::localized_format!("MIDI {}   ·   Sung {}", note_name(midi), note_name(p)),
            _ => note_name(midi),
        };
        let detail = crate::localized_format!("Note {} of {}   ·   {}   ·   {}", self.index + 1, notes.len(), pitch, parts[self.index].phones());
        let line =
            ui.label(if self.data.notes.contains_key(&(self.index + 1)) { crate::localized_format!("{}   ·   Edited", detail) } else { detail });
        if prev != self.index {
            self.point = 0;
        }
        ui.ctx().accesskit_node_builder(line.id, |node| node.set_live(egui::accesskit::Live::Polite));
    }
}

fn tone_controls(ui: &mut Ui, tone: &mut Tone, note: bool) {
    ui.horizontal_wrapped(|ui| {
        let formant = if note { "Note formant" } else { "Formant" };
        let air = if note { "Note breathiness" } else { "Breathiness" };
        ui.add(Slider::new(&mut tone.formant, -4.0..=4.0).step_by(0.1).fixed_decimals(1).suffix(text(" st")).text(text(formant)))
            .on_hover_text(text("Shift vowel resonances in semitones. Lower for a darker voice, higher for a brighter voice."));
        ui.add(Slider::new(&mut tone.breathiness, 0..=100).suffix("%").text(text(air))).on_hover_text(text("Blend air into the sung vowel."));
    });
}

fn note_controls(ui: &mut Ui, edit: &mut NoteExpression, tone: Tone, depth: u32) {
    let initial = NoteVibrato { depth_cents: depth as u8, rate_hz: 5.7, start_pct: 40 };
    ui.horizontal_wrapped(|ui| {
        let mut custom = edit.tone.is_some();
        if checkbox(ui, &mut custom, text("Override tone")).changed() {
            edit.tone = custom.then_some(tone);
        }
        let mut custom = edit.vibrato.is_some();
        if checkbox(ui, &mut custom, text("Override vibrato")).changed() {
            edit.vibrato = custom.then_some(initial);
        }
    });
    // Keep the graph and navigation stationary when switching notes.
    let mut inherited = tone;
    ui.add_enabled_ui(edit.tone.is_some(), |ui| {
        tone_controls(ui, edit.tone.as_mut().unwrap_or(&mut inherited), true);
    });
    let mut defaults = initial;
    ui.add_enabled_ui(edit.vibrato.is_some(), |ui| {
        let v = edit.vibrato.as_mut().unwrap_or(&mut defaults);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().slider_width = 68.;
            ui.add(Slider::new(&mut v.depth_cents, 0..=100).suffix(text(" cents")).text(text("Depth")))
                .on_hover_text(text("Set zero to sing this note without vibrato."));
            ui.add(Slider::new(&mut v.rate_hz, 2.0..=10.0).step_by(0.1).fixed_decimals(1).suffix(" Hz").text(text("Rate")));
            ui.add(Slider::new(&mut v.start_pct, 0..=95).suffix("%").text(text("Start")))
                .on_hover_text(text("Start vibrato this far into the vowel."));
        });
    });
}
