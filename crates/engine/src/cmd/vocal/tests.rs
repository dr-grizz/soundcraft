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
