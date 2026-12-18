//! Desktop singer picker. Keep only the selection between dialog visits.
//! Reference paths and profile creation fields never enter the session.
use crate::{SoundApp, localization::text, widgets::named_text_field};
use serde_json::{Value, json};
use soundcraft_model::ClipId;

#[derive(Clone, Debug, Default, PartialEq)]
enum Singer {
    #[default]
    Native,
    Bank(String),
    Profile(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::dialogs) struct Selection {
    singer: Singer,
    convert: Option<String>,
}

impl Selection {
    pub(super) fn native(&self) -> bool {
        self.singer == Singer::Native
    }
    pub(super) fn caption(&self) -> String {
        let source = match &self.singer {
            Singer::Native => text("Sample bank").to_string(),
            Singer::Bank(name) => format!("DiffSinger · {name}"),
            Singer::Profile(name) => format!("SoulX · {name}"),
        };
        match &self.convert {
            None => source,
            Some(name) => format!("{source}  →  SoulX · {name}"),
        }
    }
    pub(super) fn apply(&self, v: &mut Value) {
        match &self.singer {
            Singer::Native => {}
            Singer::Bank(name) => v["diffsinger"] = json!(name),
            Singer::Profile(name) => v["soulx"] = json!(name),
        }
        if let Some(name) = &self.convert {
            v["convert"] = json!(name);
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
enum Edit {
    #[default]
    None,
    Bank,
    Profile,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Library {
    pub selected: Selection,
    catalog: Option<Value>,
    edit: Edit,
    name: String,
    path: String,
    recording: String,
    aligned: bool,
    message: String,
}
impl Library {
    fn refresh(&mut self, app: &mut SoundApp) {
        match app.run("vocal.library", json!({})) {
            Ok(data) => self.catalog = Some(data),
            Err(e) => {
                self.catalog = Some(Value::Null);
                self.message = e;
            }
        }
    }
    pub(super) fn show(&mut self, ui: &mut egui::Ui, app: &mut SoundApp, clip: Option<ClipId>) {
        if self.catalog.is_none() {
            self.refresh(app);
        }
        let height = (ui.ctx().content_rect().height() - 320.).clamp(160., 480.);
        egui::ScrollArea::vertical().id_salt("voice_catalog").max_height(height).show(ui, |ui| {
            self.picker(ui);
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.edit, Edit::None, text("Library"));
                ui.selectable_value(&mut self.edit, Edit::Bank, text("Add singer"));
                ui.selectable_value(&mut self.edit, Edit::Profile, text("Create profile"));
                if ui.button(text("Refresh")).clicked() {
                    self.refresh(app);
                }
            });
            match self.edit {
                Edit::None => {
                    ui.label(text("Render English MIDI phrases up to 30 seconds. Mute earlier takes before listening."));
                    if let Some(dir) = self.catalog.as_ref().and_then(|v| v["folder"].as_str()) {
                        ui.small(dir);
                    }
                }
                _ => self.form(ui, app, clip),
            }
            if !self.message.is_empty() {
                ui.label(&self.message);
            }
        });
    }
    fn picker(&mut self, ui: &mut egui::Ui) {
        let Some(data) = &self.catalog else { return };
        let names = |key: &str| data[key].as_array().into_iter().flatten().filter_map(Value::as_str);
        ui.strong(text("Singing voice"));
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.selected.singer, Singer::Native, text("Sample bank"));
            for artist in names("diffsinger") {
                ui.selectable_value(&mut self.selected.singer, Singer::Bank(artist.into()), format!("DiffSinger · {artist}"));
            }
            for artist in names("aligned") {
                ui.selectable_value(&mut self.selected.singer, Singer::Profile(artist.into()), format!("SoulX · {artist}"));
            }
        });
        match &self.selected.singer {
            Singer::Native => {
                ui.label(text("Choose an oto.ini bank below. Pitch and velocity select recordings."));
            }
            Singer::Bank(_) => {
                ui.label(text("Follows English lyrics and pitch curves. Use brackets to adjust pronunciation."));
            }
            Singer::Profile(_) => {
                ui.label(text("Sings from the notes and pitch curves. Tone controls are unavailable for direct profile synthesis."));
            }
        }
        ui.separator();
        ui.strong(text("Voice conversion"));
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.selected.convert, None, text("Off"));
            for artist in names("profiles") {
                ui.selectable_value(&mut self.selected.convert, Some(artist.into()), artist);
            }
        });
        ui.label(text("Choose a profile to change the singer with SoulX. Audio stays on this computer."));
    }

    fn form(&mut self, ui: &mut egui::Ui, app: &mut SoundApp, clip: Option<ClipId>) {
        let bank = self.edit == Edit::Bank;
        if bank {
            ui.label(text("Unzip a trusted English DiffSinger bank and choose its top-level dsconfig.yaml. Keep the folder in place."));
        } else {
            ui.label(text(
                "Choose 3–20 seconds of isolated singing you own or have permission to use. A private audio copy is saved for voice conversion.",
            ));
        }
        let label = text("Library name");
        ui.horizontal(|ui| {
            ui.label(label);
            named_text_field(ui.add(egui::TextEdit::singleline(&mut self.name).char_limit(64)), label);
        });
        let (label, purpose) = if bank { ("Singer file", "vocal.diffsinger") } else { ("Recording", "vocal.recording") };
        let path = if bank { &mut self.path } else { &mut self.recording };
        super::vocal_path(app, ui, label, "Browse…", purpose, path, None);
        if !bank {
            ui.add_enabled(clip.is_some(), egui::Checkbox::new(&mut self.aligned, text("Recording matches this clip’s saved lyrics and timing")));
            ui.small(text("Matching MIDI also enables direct singing. Audio must start at the clip origin."));
        }
        let action = if bank { "Register singer" } else { "Save profile" };
        let enabled = !path.trim().is_empty() && !self.name.trim().is_empty();
        if ui.add_enabled(enabled, egui::Button::new(text(action))).clicked() {
            let mut params = json!({"name":self.name.trim(),"path":path.trim()});
            if !bank && self.aligned {
                params["clip"] = json!(clip);
            }
            let id = if bank { "vocal.install" } else { "vocal.profile" };
            match app.run(id, params) {
                Ok(_) => {
                    let name = self.name.trim().to_string();
                    if bank {
                        self.selected = Selection { singer: Singer::Bank(name), convert: None };
                    } else if self.aligned {
                        self.selected = Selection { singer: Singer::Profile(name), convert: None };
                    } else {
                        self.selected.convert = Some(name);
                    }
                    self.message = text("Saved in the local voice library").into();
                    self.name.clear();
                    path.clear();
                    self.aligned = false;
                    self.edit = Edit::None;
                    self.refresh(app);
                }
                Err(e) => self.message = e,
            }
            app.ui.status = self.message.clone();
        }
    }
}
