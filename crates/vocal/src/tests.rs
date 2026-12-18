use super::{Note, read_ust, render};
use soundcraft_dsp::pitch_detect::yin;

const RATE: u32 = 48_000;

fn tone() -> Vec<f32> {
    (0..RATE / 2).map(|i| (std::f32::consts::TAU * 220.0 * i as f32 / RATE as f32).sin() * 0.4).collect()
}

#[test]
fn layered_banks_select_the_closest_register_then_effort_and_use_its_timing() {
    let oto = b"#soundcraft-layer=57,112\nstrong.wav=aa,0,20,0,20,5\n\
                #soundcraft-layer=57,56\nsoft.wav=aa,0,50,0,50,12\n\
                #soundcraft-layer=61,112\nhigh.wav=aa,0,30,0,30,7";
    let bank = super::Voicebank::parse(oto).unwrap();
    let mut note = Note::new("aa".into(), 58, 0, 20000);
    note.velocity = 84;
    note.gain = 2.0;
    assert_eq!(bank.layer("aa", &note), Some(super::Layer { pitch: 57, velocity: 56 }));
    let take = render(std::slice::from_ref(&note), oto, RATE, 4800, |file| {
        assert_eq!(file, "soft.wav");
        Ok(tone())
    })
    .unwrap();
    assert_eq!(take.preroll, 2400);
    note.velocity = 85;
    assert_eq!(bank.layer("aa", &note).unwrap().velocity, 112);
    note.pitch = 60;
    note.velocity = 56;
    assert_eq!(bank.layer("aa", &note).unwrap().pitch, 61);
}

#[test]
fn classic_duplicates_keep_the_first_take_but_layer_tags_must_be_unambiguous() {
    let duplicate = "first.wav=a,0,0,0,0,0\nother.wav=a,0,0,0,0,0";
    render(&[Note::new("a".into(), 57, 0, 20000)], duplicate.as_bytes(), RATE, 0, |file| {
        assert_eq!(file, "first.wav");
        Ok(tone())
    })
    .unwrap();
    for tag in ["", "60", "128,88", "60,0", "60,128", "60,88,112"] {
        let oto = format!("#soundcraft-layer={tag}\nvoice.wav=a,0,0,0,0,0");
        assert!(super::Voicebank::parse(oto.as_bytes()).is_err());
    }
    assert!(super::Voicebank::parse(format!("#soundcraft-layer=57,88\n{duplicate}").as_bytes()).is_err());
}

#[test]
fn ust_intensity_selects_a_layer_without_capping_gain_at_midi_velocity() {
    let ust = b"[#SETTING]\nTempo=120\n[#0000]\nLyric=a\nLength=480\nNoteNum=60\nIntensity=160\n[#TRACKEND]\n";
    let notes = read_ust(ust, RATE).unwrap();
    assert_eq!(notes[0].velocity, 127);
    assert!((notes[0].gain - 1.6).abs() < 1e-6);
}

#[test]
fn a_layered_sung_phrase_releases_into_silence_but_sustains_into_the_next_note() {
    let bank = b"#soundcraft-layer=57,88\nvowel.wav=aa,0,0,0,0,0";
    let mut first = Note::new("aa".into(), 57, 0, 24000);
    first.articulation = Some(super::Articulation { alias: "aa".into(), ..Default::default() });
    let second = Note { start: 24000, end: 48000, ..first.clone() };
    let take = render(&[first, second], bank, RATE, 0, |_| Ok(tone())).unwrap();
    let power = |end: usize| take.samples[end - 1800..end - 400].iter().map(|v| v * v).sum::<f32>();
    assert!(power(24000) > 3. * power(48000));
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

#[test]
fn english_split_keeps_clusters_and_moves_the_release_to_the_last_held_note() {
    let words = super::pronounce("Hello, world +! [S T R EY1 N JH]").unwrap();
    assert_eq!(words.iter().map(|p| p.phones()).collect::<Vec<_>>(), ["HH AH", "L OW", "W ER", "ER L D", "S T R EY N JH"]);
    assert!(words[3].held);
    assert_eq!(super::pronounce("don't").unwrap()[0].phones(), "D OW N T");
    let curly = super::pronounce("Don’t").unwrap();
    assert_eq!(curly[0].phones(), super::pronounce("don't").unwrap()[0].phones());
    assert_eq!(curly[0].word, "Don't");
    for bad in ["+ one", "[ZZZ]", "[SH]", "[AH", "nonsenseqzx"] {
        assert!(super::pronounce(bad).is_err(), "{bad}");
    }
}

#[test]
fn closing_consonants_are_spliced_even_when_they_are_unpitched() {
    let parts = super::pronounce("ice").unwrap();
    let bank = b"v.wav=ay,0,0,0,0,0\ns.wav=ay s,0,0,0,0,0";
    let mut sounds = super::resolve_english(bank, &parts, &[]).unwrap();
    let sound = sounds.remove(0).unwrap();
    assert_eq!(sound.samples(), ["ay", "ay s"]);
    assert!(!sound.approximate);
    let mut n = Note::new(sound.alias.clone(), 60, 0, 24000);
    n.articulation = Some(sound);
    let take = render(&[n], bank, RATE, 0, |file| Ok(if file == "v.wav" { tone() } else { vec![0.38; 3600] })).unwrap();
    assert_eq!(take.samples.len(), 24000);
    assert!(take.samples[22000..23000].iter().all(|s| *s > 0.35));
    let cv = super::resolve_english(b"one.wav=a,0,0,0,0,0\none.wav=i,0,0,0,0,0\none.wav=s,0,0,0,0,0", &parts, &[]).unwrap();
    let approx = cv[0].as_ref().unwrap();
    assert!(approx.approximate);
    assert_eq!(approx.samples(), ["a", "i", "s"]);
}

#[test]
fn glide_bends_only_joined_notes_without_moving_the_beat_or_rests() {
    let mut notes = [Note::new("a".into(), 57, 0, 24000), Note::new("a".into(), 64, 24000, 48000)];
    let synth = |notes: &[Note], ms| super::render_with_transition(notes, b"one.wav=a,0,0,0,0,0", RATE, 0, ms, |_| Ok(tone())).unwrap().samples;
    let straight = synth(&notes, 0);
    let sung = synth(&notes, 150);
    assert_eq!(sung.len(), straight.len());
    assert!(sung[..16000] == straight[..16000], "glide changed the steady part of the note");
    let pitch = |x: &[f32]| yin(&x[22300..23800], RATE as f32, 80., 600., 0.2).unwrap();
    assert!(pitch(&sung) > pitch(&straight) + 10.);
    assert!(sung[23900..24100].iter().any(|v| v.abs() > 0.18));
    notes[1].start += 4800;
    assert_eq!(synth(&notes, 150), synth(&notes, 0));
}

fn expressive_take(settings: super::NoteExpression) -> Vec<f32> {
    let mut notes = [Note::new("a".into(), 57, 0, 48000), Note::new("a".into(), 57, 48000, 96000)];
    let mut expression = super::Expression::default();
    expression.notes.insert(2, settings);
    expression.apply(&mut notes).unwrap();
    render(&notes, b"one.wav=a,0,20,0,0,0", RATE, 0, |_| {
        let mut input = tone();
        for (i, x) in input.iter_mut().enumerate() {
            *x += 0.18 * (std::f32::consts::TAU * 1100. * i as f32 / RATE as f32).sin();
        }
        Ok(input)
    })
    .unwrap()
    .samples
}

#[test]
fn a_drawn_curve_bends_the_selected_vowel_and_custom_vibrato_waits_for_its_start() {
    let dry = expressive_take(Default::default());
    let curve = super::NoteExpression { pitch_cents: [-150, -150, -150, 0, 0, 0, 150, 150, 150], ..Default::default() };
    let bent = expressive_take(curve);
    let f = |x: &[f32], i| yin(&x[i..i + 2400], RATE as f32, 80., 400., 0.2).unwrap();
    assert_eq!(dry[..48400], bent[..48400]);
    assert!(f(&bent, 54000) < f(&dry, 54000) - 12.);
    assert!(f(&bent, 87000) > f(&dry, 87000) + 12.);
    assert!((f(&bent, 70000) - 220.).abs() < 2.);
    let vib = |rate_hz| {
        expressive_take(super::NoteExpression { vibrato: Some(super::NoteVibrato { depth_cents: 70, rate_hz, start_pct: 50 }), ..Default::default() })
    };
    let slow = vib(4.);
    assert_eq!(slow[..71000], dry[..71000]);
    assert!(f(&slow, 86000) > f(&dry, 86000) + 4.);
    assert!(f(&slow, 86000) > f(&vib(6.), 86000) + 5.);
}

#[test]
fn formant_moves_the_spectral_peak_with_stable_pitch_and_breath_is_repeatable() {
    let take =
        |formant, breathiness| expressive_take(super::NoteExpression { tone: Some(super::Tone { formant, breathiness }), ..Default::default() });
    let dry = take(0., 0);
    let bright = take(3.2, 0);
    let dark = take(-3.8, 0);
    let air = take(0., 65);
    let partial = |x: &[f32], k: f64| {
        let mut sum = (0., 0.);
        for (i, s) in x[60000..84000].iter().enumerate() {
            let (a, b) = (std::f64::consts::TAU * 220. * k * i as f64 / f64::from(RATE)).sin_cos();
            sum.0 += a * f64::from(*s);
            sum.1 += b * f64::from(*s);
        }
        sum.0.hypot(sum.1)
    };
    assert!(partial(&bright, 6.) > partial(&bright, 5.));
    assert!(partial(&dark, 4.) > partial(&dark, 5.));
    for x in [&bright, &dark, &air] {
        assert_eq!(x.len(), dry.len());
        assert_eq!(x[..48400], dry[..48400]);
        assert!((yin(&x[64000..68096], RATE as f32, 80., 400., 0.2).unwrap() - 220.).abs() < 2.);
    }
    assert_eq!(take(0., 65), air);
    assert!(partial(&air, 12.5) > partial(&dry, 12.5) + 0.1);
}
