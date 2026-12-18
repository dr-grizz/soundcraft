use super::ID;
use crate::Engine;
use craft_audio::{AudioBuffer, EncodeOptions};
use serde_json::json;
use soundcraft_midi::{Note, Sequence};
use soundcraft_model::{ChannelFormat, Clip, TrackKind};
use soundcraft_time::Range;
use std::fs;

fn write_sample(path: &std::path::Path) {
    let samples = (0..22050).map(|i| (std::f32::consts::TAU * 220.0 * i as f32 / 44_100.0).sin() * 0.25).collect::<Vec<_>>();
    let audio = AudioBuffer { sample_rate: 44_100, channels: vec![samples.clone(), samples] };
    fs::write(path, craft_audio::encode(&audio, &EncodeOptions::default()).unwrap()).unwrap();
}

#[test]
fn midi_render_obeys_the_tempo_map_and_survives_undo_and_reopening_without_the_bank() {
    let d = tempfile::tempdir().unwrap();
    let oto = d.path().join("oto.ini");
    let wav = d.path().join("a.wav");
    fs::write(&oto, "a.wav=a,0,20,0,20,10").unwrap();
    let mut engine = Engine::default();
    let s = engine.session_mut();
    let id = s.new_clip_id();
    let track = s.add_track(TrackKind::Midi, ChannelFormat::Mono, None);
    s.tempo.set_tempo(1920, 60.0).unwrap();
    let mut seq = Sequence::default();
    seq.notes.push(Note { pitch: 62, start: 0, length: 1920, velocity: 100, release_velocity: 64, channel: 0 });
    let clip = Clip::midi(id, "Melody", 24000, 96000, seq);
    s.track_mut(track).unwrap().playlist_mut().unwrap().clips.push(clip);
    let params = json!({"clip":id,"oto":oto,"aliases":["a"]});
    let before = engine.session().to_json().unwrap();
    assert!(engine.execute(ID, &params).is_err());
    assert_eq!(engine.session().to_json().unwrap(), before);
    write_sample(&wav);
    let result = engine.execute(ID, &params).unwrap();
    let start = result["start"].as_i64().unwrap();
    assert!(start < 24000);
    assert_eq!(start + result["frames"].as_i64().unwrap(), 96000);
    assert!(engine.undo());
    assert_eq!(engine.session().to_json().unwrap(), before);
    assert!(engine.redo());
    let session = d.path().join("song.scraft");
    engine.execute("session.save_as", &json!({"path":session})).unwrap();
    fs::remove_file(wav).unwrap();
    fs::remove_file(oto).unwrap();
    let mut reopened = Engine::default();
    reopened.execute("session.open", &json!({"path":session})).unwrap();
    let mix = soundcraft_mix::render_range(reopened.session(), Range::new(0, 96000), 512);
    assert!(mix[0][..start as usize].iter().all(|x| *x == 0.0));
    assert!(mix[0][72000..].iter().any(|x| x.abs() > 0.01));
}

#[cfg(unix)]
#[test]
fn a_voicebank_cannot_follow_sample_links_outside_its_directory() {
    let d = tempfile::tempdir().unwrap();
    let bank = d.path().join("bank");
    fs::create_dir(&bank).unwrap();
    let oto = bank.join("oto.ini");
    let ust = d.path().join("a.ust");
    fs::write(&oto, "a.wav=a,0,20,0,20,10").unwrap();
    fs::write(&ust, "[#SETTING]\nTempo=120\n[#0000]\nLyric=a\nLength=480\nNoteNum=62\n[#TRACKEND]\n").unwrap();
    let wav = d.path().join("outside.wav");
    write_sample(&wav);
    std::os::unix::fs::symlink(&wav, bank.join("a.wav")).unwrap();
    let mut engine = Engine::default();
    let err = engine.execute(ID, &json!({"ust":ust,"oto":oto})).unwrap_err();
    assert!(err.to_string().contains("outside"), "{err}");
    assert!(!engine.is_dirty());
}

#[test]
fn preview_and_audio_agree_on_the_sung_note_and_its_release_after_velocity_edits() {
    let dir = tempfile::tempdir().unwrap();
    let oto = dir.path().join("oto.ini");
    fs::write(
        &oto,
        "#soundcraft-layer=45,112\nlow.wav=g aa,0,0,0,0,0\nlow_d.wav=aa d,0,0,0,0,0\n\
        #soundcraft-layer=57,56\nquiet.wav=g aa,0,0,0,0,0\n\
        #soundcraft-layer=57,88\nrelease.wav=aa d,0,0,0,0,0\n\
        #soundcraft-layer=57,112\nloud.wav=g aa,0,0,0,0,0",
    )
    .unwrap();
    write_sample(&dir.path().join("loud.wav"));
    write_sample(&dir.path().join("release.wav"));
    let mut e = Engine::default();
    let track = e.execute("track.new", &json!({"kind":"midi"})).unwrap()["tracks"][0].clone();
    let clip = e.execute("midi.new_clip", &json!({"track":track,"length":48000})).unwrap()["clip"].clone();
    e.execute("midi.note_add", &json!({"clip":clip,"start_ticks":0,"pitch":56,"velocity":50,"length_ticks":960})).unwrap();
    let params = json!({"clip":clip,"lyrics":"[G AA D]","oto":oto});
    let first = e.execute("vocal.preview", &params).unwrap();
    assert_eq!(first["syllables"][0]["layer"], json!({"pitch":57,"velocity":56}));
    e.execute("midi.note_edit", &json!({"clip":clip,"index":0,"velocity":110})).unwrap();
    let next = e.execute("vocal.preview", &params).unwrap();
    let mut low = params.clone();
    low["expression"] = json!({"register": -12});
    let lower = e.execute("vocal.preview", &low).unwrap();
    assert_eq!(lower["syllables"][0]["pitch"], 56);
    assert_eq!(lower["syllables"][0]["sung_pitch"], 44);
    assert_eq!(lower["syllables"][0]["sample_layers"], json!([{"pitch":45,"velocity":112},{"pitch":45,"velocity":112}]));
    // Only the original register has samples on disk.
    assert!(e.execute(ID, &low).is_err());
    assert_eq!(next["syllables"][0]["velocity"], 110);
    assert_eq!(next["syllables"][0]["sample_layers"], json!([{"pitch":57,"velocity":112},{"pitch":57,"velocity":88}]));
    assert_eq!(e.execute(ID, &params).unwrap()["notes"], 1);
}

#[test]
fn english_lyrics_are_editable_undoable_and_reusable_after_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let oto = dir.path().join("oto.ini");
    fs::write(&oto, "one.wav=hh ah,0,0,0,0,0\none.wav=custom,0,0,0,0,0").unwrap();
    write_sample(&dir.path().join("one.wav"));
    let mut e = Engine::default();
    let track = e.execute("track.new", &json!({"kind":"midi"})).unwrap()["tracks"][0].clone();
    let clip = e.execute("midi.new_clip", &json!({"track":track,"length":48000})).unwrap()["clip"].clone();
    for tick in [0, 960] {
        e.execute("midi.note_add", &json!({"clip":clip,"start_ticks":tick,"pitch":60,"length_ticks":960})).unwrap();
    }
    let before = e.session().to_json().unwrap();
    let preview = e.execute("vocal.preview", &json!({"clip":clip,"lyrics":"Hello","oto":oto})).unwrap();
    assert_eq!(preview["missing"], 1);
    assert_eq!(preview["syllables"][1]["phones"], "L OW");
    assert!(e.execute("vocal.lyrics", &json!({"clip":clip,"lyrics":"Hello world"})).is_err());
    assert!(e.execute(ID, &json!({"clip":clip,"lyrics":"Hello","oto":oto})).is_err());
    assert_eq!(e.session().to_json().unwrap(), before);
    let applied = json!({"clip":clip,"lyrics":"Hello","overrides":["","custom"],"transition_ms":82,"vibrato_cents":26});
    e.execute("vocal.lyrics", &applied).unwrap();
    assert!(e.undo());
    assert_eq!(e.session().to_json().unwrap(), before);
    assert!(e.redo());
    let path = dir.path().join("lyrics.scraft");
    e.execute("session.save_as", &json!({"path":path})).unwrap();
    let mut reopened = Engine::default();
    reopened.execute("session.open", &json!({"path":path})).unwrap();
    let params = json!({"clip":clip,"oto":oto});
    let checked = reopened.execute("vocal.preview", &params).unwrap();
    assert_eq!(checked["overrides"], applied["overrides"]);
    assert_eq!(checked["vibrato_cents"], 26);
    assert_eq!(checked["missing"], 0);
    let result = reopened.execute(ID, &params).unwrap();
    assert_eq!(result["transition_ms"], 82);
    assert_eq!(result["notes"], 2);
    assert!(reopened.undo());
    let take = super::vocal_request(&reopened, &params).unwrap().prepare().unwrap();
    reopened.execute("vocal.lyrics", &json!({"clip":clip,"lyrics":"hello","overrides":["","custom"]})).unwrap();
    reopened.offer_vocal(take);
    assert!(reopened.execute(ID, &params).is_err());
    assert_eq!(reopened.session().tracks.len(), 1);
    reopened.execute("vocal.lyrics", &json!({"clip":clip,"lyrics":""})).unwrap();
    assert!(reopened.execute("vocal.preview", &params).is_err());
}

#[test]
fn expression_edits_validate_before_commit_and_round_trip_with_the_line() {
    let mut e = Engine::default();
    let track = e.execute("track.new", &json!({"kind":"midi"})).unwrap()["tracks"][0].clone();
    let clip = e.execute("midi.new_clip", &json!({"track":track,"length":48000})).unwrap()["clip"].clone();
    e.execute("midi.note_add", &json!({"clip":clip,"start_ticks":0,"pitch":60,"length_ticks":960})).unwrap();
    e.execute("vocal.lyrics", &json!({"clip":clip,"lyrics":"one","vibrato_cents":24})).unwrap();
    let before = e.session().to_json().unwrap();
    for bad in [
        json!({"register":-13}),
        json!({"register":2.5}),
        json!({"tone":{"formant":5}}),
        json!({"tone":{"breathiness":101}}),
        json!({"notes":{"0":{}}}),
        json!({"notes":{"2":{}}}),
        json!({"notes":{"1":{"pitch_cents":[0,0]}}}),
        json!({"notes":{"1":{"pitch_cents":[0,0,0,0,-201,0,0,0,0]}}}),
        json!({"notes":{"1":{"vibrato":{"depth_cents":50,"rate_hz":0.,"start_pct":30}}}}),
    ] {
        assert!(e.execute("vocal.lyrics", &json!({"clip":clip,"expression":bad})).is_err());
        assert_eq!(before, e.session().to_json().unwrap());
    }
    let edit = json!({"register":-4,"tone":{"formant":-1.5,"breathiness":12},"notes":{"1":{
        "pitch_cents":[-70,-23,0,1,2,1,0,-10,-22],
        "tone":{"formant":1.0,"breathiness":20},
        "vibrato":{"depth_cents":32,"rate_hz":5.5,"start_pct":45}
    }}});
    e.execute("vocal.lyrics", &json!({"clip":clip,"expression":edit})).unwrap();
    assert!(e.undo());
    assert_eq!(before, e.session().to_json().unwrap());
    assert!(e.redo());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sung.scraft");
    e.execute("session.save_as", &json!({"path":path})).unwrap();
    let mut reopened = Engine::default();
    reopened.execute("session.open", &json!({"path":path})).unwrap();
    let line = reopened.execute("vocal.preview", &json!({"clip":clip})).unwrap();
    assert_eq!(line["lyrics"], "one");
    assert_eq!(line["vibrato_cents"], 24);
    assert_eq!(line["expression"], edit);
    assert_eq!(line["syllables"][0]["pitch"], 60);
    assert_eq!(line["syllables"][0]["sung_pitch"], 56);
    let original = reopened.execute("vocal.preview", &json!({"clip":clip,"expression":{}})).unwrap();
    assert_eq!(original["syllables"][0]["sung_pitch"], 60);
    let oto = dir.path().join("oto.ini");
    assert!(reopened.execute(ID, &json!({"clip":clip,"oto":oto,"aliases":["a"],"expression":edit})).is_err());
}

#[test]
fn invalid_register_at_either_limit_leaves_the_previous_line_in_place() {
    let mut e = Engine::default();
    let track = e.execute("track.new", &json!({"kind":"midi"})).unwrap()["tracks"][0].clone();
    let clip = e.execute("midi.new_clip", &json!({"track":track,"length":48000})).unwrap()["clip"].clone();
    for (tick, pitch) in [(0, 24), (960, 108)] {
        e.execute("midi.note_add", &json!({"clip":clip,"start_ticks":tick,"pitch":pitch,"length_ticks":960})).unwrap();
    }
    e.execute("vocal.lyrics", &json!({"clip":clip,"lyrics":"thin ice"})).unwrap();
    let before = e.session().to_json().unwrap();
    for shift in [-1, 1] {
        let p = json!({"clip":clip,"expression":{"register":shift}});
        assert!(e.execute("vocal.preview", &p).is_err());
        assert!(e.execute("vocal.lyrics", &p).is_err());
        assert_eq!(before, e.session().to_json().unwrap());
    }
}
