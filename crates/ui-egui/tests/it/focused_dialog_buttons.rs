//! Enter on a focused dialog button, checkbox, radio button or combo box acts on that widget and does not press the
//! dialog's default button.

use std::path::PathBuf;

use craft_audio::EncodeFormat;
use egui::accesskit::Role;
use egui::epaint::ClippedShape;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use serde_json::json;
use soundcraft_model::GroupId;
use soundcraft_ui_egui::dialogs::{Dialog, ask_to_save};
use soundcraft_ui_egui::{Services, SoundApp, menus};

fn harness(app: SoundApp) -> Harness<'static, SoundApp> {
    let mut h =
        Harness::builder().with_context_setup(soundcraft_ui_egui::framework::install_headless).with_size(vec2(1600.0, 1000.0)).build_ui_state(
            |ui, app: &mut SoundApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
    h.run_steps(3);
    h
}

/// Gives the button the keyboard focus, then presses Enter.
fn enter_on(h: &mut Harness<'_, SoundApp>, button: &str) {
    enter_on_widget(h, Role::Button, button);
}

/// Gives the widget the keyboard focus, then presses Enter.
fn enter_on_widget(h: &mut Harness<'_, SoundApp>, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).focus();
    h.run_steps(2);
    h.event(Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(1);
    h.event(Event::Key { key: Key::Enter, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

#[test]
fn enter_on_a_focused_cancel_closes_the_dialog_without_its_action() {
    let mut app = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, Services::default());
    let groups = app.engine.session().groups.len();
    menus::invoke_menu(&mut app, "track.group", "Track > Group...");
    let mut h = harness(app);
    assert_eq!(h.state().dialogs.open_name(), Some("group"));
    enter_on(&mut h, "Cancel");
    assert_eq!(h.state().dialogs.open_name(), None);
    assert_eq!(h.state().engine.session().groups.len(), groups);
}

#[test]
fn enter_on_a_focused_dont_save_closes_without_saving() {
    let mut app = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, Services::default());
    app.run("mix.mute", json!({"track": "Kick"})).unwrap();
    menus::invoke_menu(&mut app, "session.close", "File > Close Session");
    let mut h = harness(app);
    assert_eq!(h.state().dialogs.open_name(), Some("save_changes"));
    enter_on(&mut h, "Don't Save");
    assert_eq!(h.state().dialogs.open_name(), None, "no Save As prompt");
    assert!(h.state().engine.session().tracks.is_empty());
}

#[test]
fn enter_on_a_focused_browse_browses_without_pressing_ok() {
    let picked = "picked/Song.scraft";
    let services = Services { pick_open: Some(Box::new(move |_, _| Some(PathBuf::from(picked)))), ..Services::default() };
    let mut app = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, services);
    menus::invoke_menu(&mut app, "session.open", "File > Open Session...");
    let mut h = harness(app);
    enter_on(&mut h, "Browse…");
    assert!(matches!(&h.state().dialogs.open, Some(Dialog::PathPrompt { path, .. }) if path == picked));
    assert!(h.state().engine.session().track_by_name("Kick").is_some(), "the demo session is still open");
}

#[test]
fn enter_on_a_focused_browse_in_bounce_mix_does_not_bounce() {
    let picked = "picked/Mix.flac";
    let services = Services { pick_save: Some(Box::new(move |_, _| Some(PathBuf::from(picked)))), ..Services::default() };
    let mut app = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, services);
    menus::invoke_menu(&mut app, "file.bounce_mix", "File > Bounce Mix...");
    let mut h = harness(app);
    enter_on(&mut h, "Browse…");
    assert!(h.state().bounce.is_none(), "Enter on Browse started a bounce");
    assert!(matches!(&h.state().dialogs.open, Some(Dialog::Bounce { path, format, .. }) if path == picked && *format == EncodeFormat::Flac));
}

#[test]
fn enter_on_a_focused_default_button_runs_its_action_once() {
    let mut app = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, Services::default());
    let tracks = app.engine.session().tracks.len();
    assert!(app.dialogs.open_for_command(&app.engine, "track.new"));
    let mut h = harness(app);
    enter_on(&mut h, "Create");
    assert_eq!(h.state().dialogs.open_name(), None);
    assert_eq!(h.state().engine.session().tracks.len(), tracks + 1);
}

#[test]
fn enter_on_a_focused_checkbox_toggles_it_and_keeps_the_dialog_open() {
    let mut app = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, Services::default());
    menus::invoke_menu(&mut app, "file.score_setup", "File > Score Setup...");
    let mut h = harness(app);
    let Some(Dialog::ScoreSetup { show_track_names: before, .. }) = h.state().dialogs.open.clone() else { panic!("Score Setup did not open") };
    enter_on_widget(&mut h, Role::CheckBox, "Show track names");
    assert!(matches!(&h.state().dialogs.open, Some(Dialog::ScoreSetup { show_track_names, .. }) if *show_track_names != before));
}

#[test]
fn enter_on_a_focused_radio_button_picks_it_and_keeps_the_dialog_open() {
    let mut app = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, Services::default());
    menus::invoke_menu(&mut app, "edit.fades_create", "Edit > Fades > Create...");
    let mut h = harness(app);
    assert_eq!(h.state().dialogs.open_name(), Some("fades"));
    enter_on_widget(&mut h, Role::RadioButton, "Linear");
    assert!(matches!(&h.state().dialogs.open, Some(Dialog::Fades { shape }) if shape == "linear"));
}

#[test]
fn enter_with_nothing_focused_presses_the_default_button() {
    let mut app = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, Services::default());
    menus::invoke_menu(&mut app, "edit.fades_create", "Edit > Fades > Create...");
    let mut h = harness(app);
    assert_eq!(h.state().dialogs.open_name(), Some("fades"));
    h.event(Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert_eq!(h.state().dialogs.open_name(), None);
}

#[test]
fn a_dialog_opened_while_a_window_button_has_the_focus_takes_enter() {
    let app = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, Services::default());
    let mut h = harness(app);
    h.get_all_by_role(Role::Button).next().expect("the window has a button").focus();
    h.run_steps(2);
    assert!(h.ctx.memory(|m| m.focused().is_some()));
    menus::invoke_menu(h.state_mut(), "edit.fades_create", "Edit > Fades > Create...");
    h.run_steps(2);
    assert_eq!(h.state().dialogs.open_name(), Some("fades"));
    h.event(Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert_eq!(h.state().dialogs.open_name(), None, "Enter pressed Create");
}

#[test]
fn the_enter_that_opens_a_dialog_does_not_press_its_default_button() {
    let mut app = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, Services::default());
    let ctx = egui::Context::default();
    soundcraft_ui_egui::framework::install_headless(&ctx);
    run_frame(&ctx, &mut app, vec![]);
    menus::invoke_menu(&mut app, "edit.fades_create", "Edit > Fades > Create...");
    run_frame(&ctx, &mut app, vec![enter_key(false), enter_up()]);
    assert_eq!(app.dialogs.open_name(), Some("fades"), "the opening Enter leaves the dialog open");
    run_frame(&ctx, &mut app, vec![enter_key(false)]);
    assert_eq!(app.dialogs.open_name(), None, "the next Enter presses Create");
}

/// Runs one frame of `app` with `events` and returns what it painted.
fn run_frame(ctx: &egui::Context, app: &mut SoundApp, events: Vec<Event>) -> Vec<ClippedShape> {
    let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 1000.0))), events, ..Default::default() };
    let mut out = ctx.run_ui(raw, |ui| {
        app.logic(ui.ctx());
        app.ui(ui);
    });
    out.textures_delta.clear();
    out.shapes
}

fn enter_key(repeat: bool) -> Event {
    Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat, modifiers: Modifiers::NONE }
}

fn enter_up() -> Event {
    Event::Key { key: Key::Enter, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE }
}

#[test]
fn the_enter_that_replaces_an_open_dialog_does_not_press_the_new_default_button() {
    let mut app = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, Services::default());
    let ctx = egui::Context::default();
    soundcraft_ui_egui::framework::install_headless(&ctx);
    menus::invoke_menu(&mut app, "setup.session", "Setup > Session");
    run_frame(&ctx, &mut app, vec![]);
    run_frame(&ctx, &mut app, vec![]);
    assert_eq!(app.dialogs.open_name(), Some("session"));
    menus::invoke_menu(&mut app, "edit.fades_create", "Edit > Fades > Create...");
    run_frame(&ctx, &mut app, vec![enter_key(false), enter_up()]);
    assert_eq!(app.dialogs.open_name(), Some("fades"), "the opening Enter leaves the new dialog open");
    run_frame(&ctx, &mut app, vec![enter_key(false)]);
    assert_eq!(app.dialogs.open_name(), None, "the next Enter presses Create");
}

#[test]
fn a_rename_dialog_that_replaces_an_open_dialog_ignores_the_enter_of_its_first_frame() {
    let mut app = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, Services::default());
    let ctx = egui::Context::default();
    soundcraft_ui_egui::framework::install_headless(&ctx);
    menus::invoke_menu(&mut app, "setup.session", "Setup > Session");
    run_frame(&ctx, &mut app, vec![]);
    run_frame(&ctx, &mut app, vec![]);
    assert_eq!(app.dialogs.open_name(), Some("session"));
    let id = app.engine.session().tracks[0].id;
    app.dialogs.open_rename_track(id, "Renamed");
    run_frame(&ctx, &mut app, vec![enter_key(false), enter_up()]);
    assert_eq!(app.dialogs.open_name(), Some("rename_track"), "the first frame's Enter leaves the new dialog open");
}

/// The first Kick clip of `app`.
fn kick_clip(app: &SoundApp) -> soundcraft_model::ClipId {
    app.engine.session().track_by_name("Kick").unwrap().clips()[0].id
}

#[test]
fn clear_auto_rename_modify_group_and_save_changes_replacing_a_dialog_ignore_the_enter_of_their_first_frame() {
    type Open = fn(&mut SoundApp);
    let cases: [(&str, Open); 4] = [
        ("clear_clips", |app| {
            let clip = kick_clip(app);
            assert!(app.dialogs.open_clear(&app.engine, vec![clip], vec![]));
        }),
        ("auto_rename", |app| {
            let clip = kick_clip(app);
            assert!(app.dialogs.open_auto_rename(&app.engine, vec![clip]));
        }),
        ("modify_group", |app| {
            let track = app.engine.session().tracks[0].id.0;
            let group = app.run("track.group", json!({"tracks": [track], "name": "Drums"})).unwrap()["group"].as_u64().unwrap();
            assert!(app.dialogs.open_modify_group(&app.engine, GroupId(group)));
        }),
        ("save_changes", |app| {
            app.run("mix.mute", json!({"track": "Kick"})).unwrap();
            assert!(ask_to_save(app, "session.close", &json!({})));
        }),
    ];
    for (name, open) in cases {
        let mut app = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, Services::default());
        let ctx = egui::Context::default();
        soundcraft_ui_egui::framework::install_headless(&ctx);
        menus::invoke_menu(&mut app, "setup.session", "Setup > Session");
        run_frame(&ctx, &mut app, vec![]);
        run_frame(&ctx, &mut app, vec![]);
        open(&mut app);
        run_frame(&ctx, &mut app, vec![enter_key(false), enter_up()]);
        assert_eq!(app.dialogs.open_name(), Some(name), "the first frame's Enter leaves the new dialog open");
    }
}

#[test]
fn a_tempo_change_dialog_that_replaces_an_open_dialog_ignores_the_enter_of_its_first_frame() {
    let mut app = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, Services::default());
    let ctx = egui::Context::default();
    soundcraft_ui_egui::framework::install_headless(&ctx);
    // A dialog in SoundCraft's own window, which leaves the rulers behind it live.
    let first = app.engine.session().tracks[0].id;
    app.dialogs.open_rename_track(first, "Audio 1");
    run_frame(&ctx, &mut app, vec![]);
    let shapes = run_frame(&ctx, &mut app, vec![]);
    assert_eq!(app.dialogs.open_name(), Some("rename_track"));
    let [left, ..] = app.edit_layout.timeline;
    let y = shapes
        .iter()
        .find_map(|c| match &c.shape {
            Shape::Text(t) if t.galley.text() == "Tempo" && t.pos.x < left => Some(t.galley.rect.translate(t.pos.to_vec2()).center().y),
            _ => None,
        })
        .expect("the Tempo ruler's label");
    let at = pos2(left + 50.0, y);
    let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    for pressed in [true, false, true] {
        run_frame(&ctx, &mut app, vec![Event::PointerMoved(at), button(pressed)]);
    }
    run_frame(&ctx, &mut app, vec![button(false), enter_key(false), enter_up()]);
    assert_eq!(app.dialogs.open_name(), Some("tempo_change"), "the first frame's Enter leaves the new dialog open");
}

#[test]
fn a_held_enter_does_not_press_the_default_button_until_it_is_pressed_again() {
    let mut app = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, Services::default());
    let ctx = egui::Context::default();
    soundcraft_ui_egui::framework::install_headless(&ctx);
    run_frame(&ctx, &mut app, vec![]);
    menus::invoke_menu(&mut app, "edit.fades_create", "Edit > Fades > Create...");
    run_frame(&ctx, &mut app, vec![enter_key(false)]);
    run_frame(&ctx, &mut app, vec![enter_key(true)]);
    run_frame(&ctx, &mut app, vec![enter_key(true)]);
    assert_eq!(app.dialogs.open_name(), Some("fades"), "the held Enter's repeats leave the dialog open");
    run_frame(&ctx, &mut app, vec![enter_up()]);
    run_frame(&ctx, &mut app, vec![enter_key(false)]);
    assert_eq!(app.dialogs.open_name(), None, "a new press of Enter presses Create");
}

#[test]
fn an_enter_held_through_opening_session_setup_presses_nothing() {
    let mut app = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, Services::default());
    let ctx = egui::Context::default();
    soundcraft_ui_egui::framework::install_headless(&ctx);
    run_frame(&ctx, &mut app, vec![]);
    let before = app.engine.session().frame_rate;
    menus::invoke_menu(&mut app, "setup.session", "Setup > Session");
    run_frame(&ctx, &mut app, vec![enter_key(false)]);
    for _ in 0..3 {
        run_frame(&ctx, &mut app, vec![enter_key(true)]);
    }
    run_frame(&ctx, &mut app, vec![]);
    assert_eq!(app.dialogs.open_name(), Some("session"), "the held Enter's repeats press no OK and open nothing in its place");
    assert_eq!(app.engine.session().frame_rate, before, "nothing was applied");
}

#[test]
fn enter_on_a_focused_combo_box_opens_it_and_keeps_the_dialog_open() {
    let mut app = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, Services::default());
    menus::invoke_menu(&mut app, "setup.session", "Setup > Session");
    let mut h = harness(app);
    assert_eq!(h.state().dialogs.open_name(), Some("session"));
    assert!(h.query_by_label("47.952").is_none());
    enter_on_widget(&mut h, Role::ComboBox, "Timecode Rate");
    assert_eq!(h.state().dialogs.open_name(), Some("session"));
    assert!(h.query_by_label("47.952").is_some(), "the Timecode Rate list is open");
}

/// Only the Delete Track question ignores a held Enter on its focused OK (#1978). Every other dialog's OK, such as
/// Group's, still answers a repeated Enter when it has the focus, as before.
#[test]
fn a_held_enter_still_presses_another_dialogs_focused_ok() {
    let mut app = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, Services::default());
    let groups = app.engine.session().groups.len();
    app.run("edit.select", json!({"tracks": ["Kick"]})).unwrap();
    menus::invoke_menu(&mut app, "track.group", "Track > Group...");
    let mut h = harness(app);
    assert_eq!(h.state().dialogs.open_name(), Some("group"));
    // Enter goes down on a checkbox, which leaves the dialog open, and stays held while the focus moves to OK.
    h.get_by_role_and_label(Role::CheckBox, "Mix group").focus();
    h.run_steps(2);
    h.event(Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(1);
    assert_eq!(h.state().dialogs.open_name(), Some("group"), "Enter on a checkbox leaves the dialog open");
    h.get_by_role_and_label(Role::Button, "OK").focus();
    h.run_steps(2);
    h.event(Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: true, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert_eq!(h.state().dialogs.open_name(), None, "the repeated Enter pressed OK");
    assert_eq!(h.state().engine.session().groups.len(), groups + 1);
}

#[test]
fn lyrics_follow_the_editor_clip_and_can_be_applied_by_keyboard_without_a_bank() {
    let mut app = SoundApp::new(soundcraft_engine::Engine::default(), None, Services::default());
    let track = app.run("track.new", json!({"kind":"midi","name":"Melody"})).unwrap()["tracks"][0].clone();
    let clip = app.run("midi.new_clip", json!({"track":track,"length":48000})).unwrap()["clip"].clone();
    for start in [0, 960] {
        app.run("midi.note_add", json!({"clip":clip,"start_ticks":start,"pitch":60,"length_ticks":960})).unwrap();
    }
    app.run("edit.select", json!({"tracks":[track],"clips":[clip]})).unwrap();
    app.ui.show_midi_editor = true;
    let mut h = harness(app);
    enter_on(&mut h, "Lyrics…");
    assert_eq!(h.state().dialogs.open_name(), Some("vocal"));
    h.get_by_role_and_label(Role::MultilineTextInput, "Lyrics").focus();
    h.run_steps(2);
    h.event(Event::Text("Hello".into()));
    h.run_steps(3);
    h.get_by_label("HH AH");
    h.get_by_label("L OW");
    h.get_by_label("Override for note 2 (C3)").focus();
    h.run_steps(2);
    h.event(Event::Text("lo".into()));
    h.run_steps(2);
    enter_on(&mut h, "Apply lyrics");
    assert_eq!(h.state().dialogs.open_name(), None);
    let saved = h.state_mut().run("vocal.preview", json!({"clip":clip})).unwrap();
    assert_eq!(saved["lyrics"], "Hello");
    assert_eq!(saved["overrides"], json!(["", "lo"]));
    h.get_by_label("Hello");
    assert_eq!(h.state().engine.session().tracks.len(), 1);
}

#[test]
fn darker_in_original_key_restores_pitch_and_keeps_other_expression_edits() {
    let mut app = SoundApp::new(soundcraft_engine::Engine::default(), None, Services::default());
    let track = app.run("track.new", json!({"kind":"midi"})).unwrap()["tracks"][0].clone();
    let clip = app.run("midi.new_clip", json!({"track":track,"length":48000})).unwrap()["clip"].clone();
    for start in [0, 960] {
        app.run("midi.note_add", json!({"clip":clip,"start_ticks":start,"pitch":60,"length_ticks":960})).unwrap();
    }
    let expression = json!({"register":-4,"tone":{"formant":0.0,"breathiness":14},"notes":{"1":{
        "tone":{"formant":1.0,"breathiness":25},"pitch_cents":[-30,-10,0,0,0,5,0,-5,0],
        "vibrato":{"depth_cents":25,"rate_hz":5.2,"start_pct":35}
    }}});
    app.run("vocal.lyrics", json!({"clip":clip,"lyrics":"three through","expression":expression})).unwrap();
    let saved = app.run("vocal.preview", json!({"clip":clip})).unwrap();
    app.run("edit.select", json!({"tracks":[track],"clips":[clip]})).unwrap();
    menus::invoke_menu(&mut app, "vocal.render", "Render Vocal");
    let mut h = harness(app);
    enter_on(&mut h, "Vocal Expression");
    enter_on(&mut h, "Darker in original key");
    h.get_by_label("Original key · Formant −2.5 st on all notes");
    enter_on(&mut h, "Apply expression");
    let applied = h.state_mut().run("vocal.preview", json!({"clip":clip})).unwrap();
    for row in applied["syllables"].as_array().unwrap() {
        assert_eq!(row["sung_pitch"], row["pitch"]);
    }
    let mut expected = saved["expression"].clone();
    expected.as_object_mut().unwrap().remove("register");
    for tone in ["/tone/formant", "/notes/1/tone/formant"] {
        *expected.pointer_mut(tone).unwrap() = json!(-2.5);
    }
    assert_eq!(applied["expression"], expected);
    assert!(h.state_mut().engine.undo());
    let restored = h.state_mut().run("vocal.preview", json!({"clip":clip})).unwrap();
    assert_eq!(restored["expression"], saved["expression"]);
}

#[test]
fn a_keyboard_pitch_edit_and_vibrato_override_follow_only_the_chosen_note() {
    let mut app = SoundApp::new(soundcraft_engine::Engine::default(), None, Services::default());
    let track = app.run("track.new", json!({"kind":"midi"})).unwrap()["tracks"][0].clone();
    let clip = app.run("midi.new_clip", json!({"track":track,"length":48000})).unwrap()["clip"].clone();
    for start in [0, 960] {
        app.run("midi.note_add", json!({"clip":clip,"start_ticks":start,"pitch":60,"length_ticks":960})).unwrap();
    }
    app.run("vocal.lyrics", json!({"clip":clip,"lyrics":"Hello"})).unwrap();
    app.run("edit.select", json!({"tracks":[track],"clips":[clip]})).unwrap();
    menus::invoke_menu(&mut app, "vocal.render", "Render Vocal");
    let mut h = harness(app);
    enter_on(&mut h, "Vocal Expression");
    h.get_by_role_and_label(Role::Slider, "Vocal register").focus();
    h.run_steps(2);
    h.key_press(Key::ArrowLeft);
    h.run_steps(3);
    enter_on(&mut h, "Next note");
    enter_on_widget(&mut h, Role::CheckBox, "Override vibrato");
    h.get_by_role_and_label(Role::Slider, "Pitch point 3 of 9").focus();
    h.run_steps(2);
    h.key_press(Key::ArrowUp);
    h.run_steps(3);
    enter_on(&mut h, "Apply expression");
    let line = h.state_mut().run("vocal.preview", json!({"clip":clip})).unwrap();
    for row in line["syllables"].as_array().unwrap() {
        assert_eq!(row["pitch"], 60);
        assert!(row["sung_pitch"].as_u64().unwrap() < 60);
    }
    let notes = &line["expression"]["notes"];
    assert!(notes.get("1").is_none());
    assert!(notes["2"]["pitch_cents"][2].as_i64().unwrap() > 0);
    assert!(notes["2"]["vibrato"]["rate_hz"].is_number());
    assert_eq!(h.state().engine.session().tracks.len(), 1);
}

#[cfg(any(unix, windows))]
#[test]
fn keyboard_voice_management_without_a_melody_does_not_render_or_edit_the_session() {
    let mut app = SoundApp::new(soundcraft_engine::Engine::default(), None, Services::default());
    menus::invoke_menu(&mut app, "vocal.render", "Render Vocal");
    let mut h = harness(app);
    enter_on(&mut h, "Voices");
    enter_on(&mut h, "Create profile");
    h.get_by_role_and_label(Role::TextInput, "Library name");
    h.get_by_role_and_label(Role::TextInput, "Recording");
    enter_on(&mut h, "Add singer");
    h.get_by_role_and_label(Role::TextInput, "Singer file");
    assert_eq!(h.state().dialogs.open_name(), Some("vocal"));
    enter_on(&mut h, "Cancel");
    assert_eq!(h.state().dialogs.open_name(), None);
    assert!(h.state().engine.session().tracks.is_empty());
}
