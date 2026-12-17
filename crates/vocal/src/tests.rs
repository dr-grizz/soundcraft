use super::{Note, read_ust, render};
use soundcraft_dsp::pitch_detect::yin;

const RATE: u32 = 48_000;

fn tone() -> Vec<f32> {
    (0..RATE / 2).map(|i| (std::f32::consts::TAU * 220.0 * i as f32 / RATE as f32).sin() * 0.4).collect()
}

#[test]
fn the_score_drives_pitch_and_silence_with_one_decode_per_file() {
    let ust = b"[#SETTING]\nTempo=120\n[#0000]\nLyric=a\nLength=480\nNoteNum=60\n[#0001]\nLyric=R\nLength=240\n[#0002]\nLyric=i\nLength=480\nNoteNum=64\n[#TRACKEND]\n";
    let notes = read_ust(ust, RATE).unwrap();
    let oto = b"one.wav=a,0,0,-300,0,0\none.wav=i,0,0,100,0,0";
    let mut loads = 0;
    let take = render(&notes, oto, RATE, 0, |_| {
        loads += 1;
        Ok(tone())
    })
    .unwrap();
    assert_eq!(loads, 1);
    assert_eq!(take.samples.len(), (RATE * 5 / 4) as usize);
    assert!(take.samples[24_000..36_000].iter().all(|&x| x == 0.0));
    for (start, hz) in [(6000, 261.63), (42_000, 329.63)] {
        let pitch = yin(&take.samples[start..start + 4096], RATE as f32, 55., 900., 0.15).unwrap();
        assert!((pitch - hz).abs() < 2.0, "{pitch} vs {hz}");
    }
}

#[test]
fn consonant_precedes_the_beat_and_the_next_note_overlaps_the_release() {
    let notes = [Note::new("a".into(), 57, 0, 24000), Note::new("i".into(), 57, 24000, 48000)];
    let first = b"a.wav=,0,50,0,40,20\ni.wav=,0,50,0,40,20";
    let take = render(&notes, first, RATE, 4000, |file| {
        let mut input = tone();
        input[..2400].fill(if file == "a.wav" { 0.8 } else { -0.8 });
        Ok(input)
    })
    .unwrap();
    assert_eq!(take.preroll, RATE as usize * 40 / 1000);
    assert!(take.samples[take.preroll / 2] > 0.7);
    assert!(take.samples[24000 + take.preroll * 3 / 4] < -0.7);
    assert_eq!(take.samples.len(), 48000 + take.preroll);
}

#[test]
fn rejects_unsafe_paths_bad_timing_and_polyphony_before_loading_audio() {
    let note = Note::new("a".into(), 60, 0, 24000);
    let valid = b"sample.wav=a,0,0,0,0,0";
    let no_load = |_: &str| panic!("unexpected file access");
    for bank in ["../x.wav=a,0,0,0,0,0", r"..\x.wav=a,0,0,0,0,0", "/x.wav=a,0,0,0,0,0", "x.wav=a,NaN,0,0,0,0", "x.wav=b,0,0,0,0,0"] {
        assert!(render(std::slice::from_ref(&note), bank.as_bytes(), RATE, 0, no_load).is_err());
    }
    assert!(render(&[note.clone(), note], valid, RATE, 0, no_load).is_err());
    assert!(read_ust(b"[#SETTING]\nTempo=0\n[#0000]\nLyric=a\nLength=480\nNoteNum=60", RATE).is_err());
}

#[test]
fn missing_event_fields_never_inherit_pitch_or_duration_from_the_previous_note() {
    for bad in ["Lyric=i\nLength=480", "Lyric=i\nNoteNum=64", "NoteNum=64\nLength=480"] {
        let ust = format!("[#SETTING]\nTempo=120\n[#0000]\nLyric=a\nLength=480\nNoteNum=60\n[#0001]\n{bad}\n[#TRACKEND]\n");
        assert!(read_ust(ust.as_bytes(), RATE).unwrap_err().contains("[#0001]"));
    }
}

#[test]
fn legacy_bank_and_score_resolve_the_same_alias_and_reject_unvoiced_audio() {
    let bank = b"x.wav=\x82\xa0,0,0,0,0,0";
    let score = b"[#SETTING]\nTempo=120\n[#0000]\nLyric=\x82\xa0\nLength=480\nNoteNum=60\n[#TRACKEND]\n";
    let notes = read_ust(score, RATE).unwrap();
    assert_eq!(notes[0].alias, "あ");
    assert!(render(&notes, bank, RATE, 0, |_| Ok(tone())).is_ok());
    assert!(render(&notes, bank, RATE, 0, |_| Ok(vec![0.0; 20000])).is_err());
}
