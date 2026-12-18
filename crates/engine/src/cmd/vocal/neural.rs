//! The native editor resolves the score. Isolated local inference workers never
//! see the session and cannot place or modify clips. No shell or network API.
use super::{
    AudioBuffer, DecodeOptions, ID, Lyrics, Note, Result, Value, VocalRequest, bad, io, json,
    voices::{self, err},
};
use craft_audio::EncodeOptions;
use io::voice_files::run;
use serde::Serialize;
use soundcraft_vocal::Take;
use std::{path::Path, process::Command};

pub(super) fn check_line(line: &Lyrics) -> Result<()> {
    if line.overrides.iter().any(|s| !s.is_empty()) {
        return Err(bad(ID, "Clear sample overrides for neural vocals. Use bracketed English phones to adjust pronunciation."));
    }
    Ok(())
}
#[derive(Serialize)]
struct Event {
    start: usize,
    end: usize,
    pitch: u8,
    phones: String,
    nucleus: usize,
    held: bool,
    gain: f64,
    breath: u8,
    formant: f32,
    hz: Vec<f64>,
}
#[derive(Serialize)]
pub(super) struct Score {
    rate: u32,
    transition_ms: u32,
    notes: Vec<Event>,
}
/// Use the singer's extra English phones only for dictionary readings.
/// Keep the generic ARPAbet text intact in the score and in sample banks.
pub(super) fn diction(part: &super::Syllable, inventory: &[String], note: Option<&Note>, rate: u32) -> (String, usize) {
    if part.stress.is_none() || inventory.is_empty() {
        return (part.phones(), part.onset.len());
    }
    let has = |p: &str| inventory.iter().any(|sound| sound == p);
    let mut sounds: Vec<_> = part.onset.iter().map(String::as_str).collect();
    // Let the stop release into an independent R on longer notes. Keep
    // the compact attack for fast passages and banks missing either part.
    let separate = note.is_some_and(|n| n.end - n.start >= rate as usize / 4);
    if !separate || !sounds.iter().all(|p| has(p)) {
        match sounds.as_slice() {
            ["T", "R"] if has("TR") => sounds = vec!["TR"],
            ["D", "R"] if has("DR") => sounds = vec!["DR"],
            _ => {}
        }
    }
    let nucleus = sounds.len();
    sounds.push(if part.vowel == "AH" && part.stress == Some(0) && has("AX") { "AX" } else { &part.vowel });
    sounds.extend(part.coda.iter().map(String::as_str));
    (sounds.join(" "), nucleus)
}

pub(super) fn score(line: &Lyrics, notes: &mut [Note], rate: u32, inventory: &[String]) -> Result<Score> {
    check_line(line)?;
    let parts = line.matched(notes.len())?;
    if notes.last().is_none_or(|n| n.end > rate as usize * 30) {
        return Err(bad(ID, "Use a MIDI phrase of up to 30 seconds for neural singing"));
    }
    line.expression.apply(notes).map_err(|e| bad(ID, e))?;
    let mut events = Vec::with_capacity(notes.len());
    for (i, (part, note)) in parts.iter().zip(notes).enumerate() {
        if note.end - note.start < (rate / 25) as usize {
            return Err(bad(ID, format!("Note {} needs at least 40 ms", i + 1)));
        }
        note.set_singing_vibrato(rate, line.vibrato_cents);
        let tone = line.expression.notes.get(&(i + 1)).and_then(|n| n.tone).unwrap_or(line.expression.tone);
        let count = ((note.end - note.start) * 200).div_ceil(rate as usize);
        let hz = (0..=count).map(|j| note.sung_hz(j as f64 / count as f64, rate)).collect();
        let (phones, nucleus) = diction(part, inventory, Some(note), rate);
        events.push(Event {
            start: note.start,
            end: note.end,
            pitch: note.pitch,
            phones,
            nucleus,
            held: part.held,
            gain: note.gain,
            breath: tone.breathiness,
            formant: tone.formant,
            hz,
        });
    }
    Ok(Score { rate, transition_ms: line.transition_ms, notes: events })
}
impl Score {
    fn length(&self) -> usize {
        self.notes.last().map_or(0, |n| n.end)
    }
    // The singer accepts a timed symbol per note, plus a 50 Hz pitch contour.
    // CMUdict's unstressed phone names need a stress digit on the vowel.
    pub(super) fn soulx(&self) -> Value {
        let mut symbols = Vec::new();
        let mut durations = Vec::new();
        let mut pitches = Vec::new();
        let mut types = Vec::new();
        let mut last = 0;
        let seconds = |n| format!("{:.7}", n as f64 / self.rate as f64);
        for note in &self.notes {
            if note.start > last {
                symbols.push("<SP>".to_owned());
                pitches.push("0".to_owned());
                types.push("1");
                durations.push(seconds(note.start - last));
            }
            let phones = note
                .phones
                .split_whitespace()
                .enumerate()
                .map(|(i, p)| if i == note.nucleus { format!("{p}1") } else { p.into() })
                .collect::<Vec<_>>();
            symbols.push(format!("en_{}", phones.join("-")));
            durations.push(seconds(note.end - note.start));
            types.push(if note.held { "3" } else { "2" });
            pitches.push(note.pitch.to_string());
            last = note.end;
        }
        let ms = (last * 1000 + self.rate as usize / 2) / self.rate as usize;
        let mut f0 = Vec::new();
        let mut i = 0;
        for frame in 0..(ms + 10) / 20 {
            let sample = frame * self.rate as usize / 50;
            while self.notes.get(i).is_some_and(|n| sample >= n.end) {
                i += 1;
            }
            let pitch = self.notes.get(i).filter(|n| sample >= n.start).map_or(0., |n| {
                let at = (sample - n.start) * (n.hz.len() - 1) / (n.end - n.start);
                n.hz[at]
            });
            f0.push(pitch);
        }
        // Interpolate in log frequency only where sung notes touch.
        for pair in self.notes.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            if a.end != b.start || self.transition_ms == 0 {
                continue;
            }
            let frame = |n: usize| (n * 50 + self.rate as usize / 2) / self.rate as usize;
            let mid = frame(b.start);
            let side = (self.transition_ms as usize).div_ceil(40).min(frame(a.end - a.start) / 3).min(frame(b.end - b.start) / 3);
            if side == 0 || mid < side || mid + side >= f0.len() {
                continue;
            }
            let start = f0[mid - side];
            let end = f0[mid + side];
            if start <= 0. || end <= 0. {
                continue;
            }
            for (j, x) in f0[mid - side..mid + side].iter_mut().enumerate() {
                let t = j as f64 / (side * 2) as f64;
                *x = start * (end / start).powf(t * t * (3. - 2. * t));
            }
        }
        let f0 = f0.iter().map(|v| format!("{v:.3}")).collect::<Vec<_>>();
        json!([{"index":format!("vocal_0_{ms}"),"time":[0,ms],"language":"English","duration":durations.join(" "),
            "phoneme":symbols.join(" "),"note_pitch":pitches.join(" "),"note_type":types.join(" "),"f0":f0.join(" ")}])
    }
}
pub(super) fn recording(path: &Path, rate: u32) -> Result<Vec<f32>> {
    let bytes = io::read_interchange_file(path, super::MAX_WAV)?;
    let (_, buffer) = craft_audio::decode_with(
        &bytes,
        path.extension().and_then(|s| s.to_str()),
        &DecodeOptions::default().with_max_samples(super::MAX_SAMPLE_VALUES as u64),
    )
    .map_err(err)?;
    let input = io::at_rate(buffer, rate, super::MAX_SAMPLE_VALUES).map_err(|e| bad(ID, e.message("Recording is too long")))?;
    let count = input.channels.len() as f32;
    let mut channels = input.channels.into_iter();
    let mut mono = channels.next().ok_or_else(|| bad(ID, "Missing reference audio"))?;
    for channel in channels {
        for (sample, x) in mono.iter_mut().zip(channel) {
            *sample += x;
        }
    }
    for sample in &mut mono {
        *sample /= count;
    }
    Ok(mono)
}

pub(super) fn level(mut audio: Vec<f32>) -> Result<Vec<f32>> {
    if audio.is_empty() || !audio.iter().all(|x| x.is_finite() && x.abs() <= 100.) {
        return Err(bad(ID, "Invalid or empty vocal audio"));
    }
    let mean = audio.iter().sum::<f32>() / audio.len() as f32;
    let mut energy = 0.;
    let mut peak = 0_f32;
    for x in &mut audio {
        *x -= mean;
        energy += *x * *x;
        peak = peak.max(x.abs());
    }
    let rms = (energy / audio.len() as f32).sqrt();
    if rms < 0.0001 {
        return Err(bad(ID, "No audible singing in the recording"));
    }
    let gain = (0.084 / rms).min(0.85 / peak);
    for x in &mut audio {
        *x *= gain;
    }
    Ok(audio)
}
pub(super) fn wav(samples: Vec<f32>, rate: u32) -> Result<Vec<u8>> {
    craft_audio::encode(&AudioBuffer { channels: vec![samples], sample_rate: rate }, &EncodeOptions::default()).map_err(err)
}
fn program(name: &str) -> Result<Command> {
    let path = voices::runtime()?.join("MacOS").join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    if !io::file_found(&path) {
        return Err(bad(ID, format!("Missing local voice component {name}. Install the vocal runtime.")));
    }
    Ok(Command::new(path))
}
pub(super) fn inspect(path: &Path) -> Result<Vec<String>> {
    let mut cmd = program("soundcraft-diffsinger")?;
    cmd.arg(path).arg("--inspect");
    serde_json::from_slice(&run(cmd, None, 1 << 20)?).map_err(err)
}

fn diffsinger(artist: &str, score: &Score) -> Result<Vec<f32>> {
    let mut cmd = program("soundcraft-diffsinger")?;
    cmd.arg(voices::bank(artist)?);
    let raw = run(cmd, Some(&serde_json::to_vec(score).map_err(err)?), 12 << 20)?;
    if raw.len() < 8 || !raw.len().is_multiple_of(4) {
        return Err(bad(ID, "Malformed neural audio"));
    }
    let mut values = raw.as_chunks::<4>().0.iter().copied();
    let sr = u32::from_le_bytes(values.next().ok_or_else(|| bad(ID, "Missing rate"))?);
    if !(16000..=96000).contains(&sr) {
        return Err(bad(ID, "Invalid neural sample rate"));
    }
    let audio = AudioBuffer { sample_rate: sr, channels: vec![values.map(f32::from_le_bytes).collect()] };
    let buf = io::at_rate(audio, score.rate, super::MAX_SAMPLE_VALUES).map_err(|e| bad(ID, e.message("Audio too long")))?;
    buf.channels.into_iter().next().ok_or_else(|| bad(ID, "No vocal samples"))
}

enum Input<'a> {
    Score(&'a Score),
    Guide(Vec<f32>),
}
fn soulx(artist: &str, input: Input<'_>, rate: u32) -> Result<Vec<f32>> {
    let direct = matches!(input, Input::Score(_));
    let profile = voices::reference(artist, direct)?;
    let dir = io::voice_files::scratch()?;
    let output = dir.path().join("vocal.wav");
    let (task, folder, file) =
        if direct { ("gen", "SoulX-Singer-GGUF", "soulx-singer-q8_0.gguf") } else { ("svc", "SoulX-Singer-SVC-GGUF", "soulx-singer-svc-q8_0.gguf") };
    let model = voices::runtime()?.join("Resources/Models").join(folder).join(file);
    if !io::file_found(&model) {
        return Err(bad(ID, format!("Missing {file}")));
    }
    let mut cmd = program("audiocpp_cli")?;
    let backend = if cfg!(all(target_os = "macos", target_arch = "aarch64")) { "metal" } else { "cpu" };
    cmd.current_dir(dir.path())
        .args(["--family", "soulx_singer", "--task", task, "--backend", backend, "--threads", "6", "--model"])
        .arg(model)
        .arg("--voice-ref")
        .arg(profile.join("reference.wav"))
        .args(["--request-option", "seed=2026", "--out"])
        .arg(&output);
    match input {
        Input::Score(score) => {
            let reference = io::read_interchange_file(&profile.join("score.json"), 4 << 20)?;
            io::write_path(dir.path().join("reference.json"), reference)?;
            io::write_path(dir.path().join("target.json"), serde_json::to_vec(&score.soulx()).map_err(err)?)?;
            cmd.args([
                "--request-option",
                "reference_metadata_file=reference.json",
                "--request-option",
                "target_metadata_file=target.json",
                "--request-option",
                "control=melody",
            ]);
        }
        Input::Guide(samples) => {
            if samples.len() > rate as usize * 30 {
                return Err(bad(ID, "Convert up to 30 seconds per phrase"));
            }
            io::write_path(dir.path().join("guide.wav"), wav(level(samples)?, rate)?)?;
            cmd.args(["--audio", "guide.wav"]);
        }
    }
    run(cmd, None, 1 << 20)?;
    recording(&output, rate)
}

fn finish(samples: Vec<f32>, rate: u32, len: usize) -> Result<Vec<f32>> {
    if samples.len().abs_diff(len) > rate as usize / 20 {
        return Err(bad(ID, "Neural vocal duration differs from score by over 50 ms"));
    }
    let mut audio = level(samples)?;
    audio.resize(len, 0.);
    let fade = (rate as usize / 200).min(len / 2);
    for i in 0..fade {
        let gain = i as f32 / fade as f32;
        audio[i] *= gain;
        audio[len - 1 - i] *= gain;
    }
    Ok(audio)
}
pub(super) fn sing(request: &VocalRequest, notes: &mut [Note]) -> Result<Take> {
    let line = &request.line.as_ref().ok_or_else(|| bad(ID, "Expected English lyrics"))?.current;
    let inventory = request.voice.diffsinger.as_deref().map(|name| inspect(&voices::bank(name)?)).transpose()?.unwrap_or_default();
    let score = score(line, notes, request.rate, &inventory)?;
    let audio = if let Some(bank) = &request.voice.diffsinger {
        diffsinger(bank, &score)?
    } else {
        soulx(request.voice.soulx.as_deref().ok_or_else(|| bad(ID, "Missing singer"))?, Input::Score(&score), request.rate)?
    };
    let mut samples = finish(audio, request.rate, score.length())?;
    if request.voice.soulx.is_some() {
        // The melody model has no velocity input. Slew the gain at note
        // changes and let the generator supply its own consonants and rests.
        let mut gain = 1_f32;
        let alpha = 1. - (-100. / request.rate as f32).exp();
        let mut i = 0;
        for (frame, x) in samples.iter_mut().enumerate() {
            if score.notes.get(i + 1).is_some_and(|n| n.start <= frame) {
                i += 1;
            }
            gain += alpha * (score.notes[i].gain as f32 - gain);
            *x *= gain.min(1.15);
        }
    }
    Ok(Take { samples, preroll: 0 })
}
pub(super) fn convert(guide: Take, rate: u32, artist: &str) -> Result<Take> {
    let len = guide.samples.len();
    let output = soulx(artist, Input::Guide(guide.samples), rate)?;
    Ok(Take { samples: finish(output, rate, len)?, preroll: guide.preroll })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_english_phones_respect_stress_holds_and_literal_readings() {
        let parts = super::super::pronounce("the + sun drift true [D R IH F T] [AH0]").unwrap();
        let inventory = ["AX".into(), "DR".into(), "TR".into()];
        let mapped: Vec<_> = parts.iter().map(|p| diction(p, &inventory, None, 48000)).collect();
        assert_eq!(
            mapped,
            [
                ("DH AX".into(), 1),
                ("AX".into(), 0),
                ("S AH N".into(), 1),
                ("DR IH F T".into(), 1),
                ("TR UW".into(), 1),
                ("D R IH F T".into(), 2),
                ("AH".into(), 0)
            ]
        );
        for part in parts {
            assert_eq!(diction(&part, &["SP".into()], None, 48000), (part.phones(), part.onset.len()));
        }
    }

    #[test]
    fn a_long_note_can_separate_the_stop_and_r_when_both_are_available() {
        let parts = super::super::pronounce("true drift").unwrap();
        let inventory = ["TR", "DR", "T", "D", "R"].map(str::to_owned);
        let long = Note::new(String::new(), 60, 0, 24000);
        let short = Note::new(String::new(), 60, 0, 4800);
        for (part, attack) in parts.iter().zip(["TR", "DR"]) {
            assert_eq!(diction(part, &inventory, Some(&long), 48000), (part.phones(), 2));
            for (note, bank) in [(&long, &inventory[..4]), (&short, &inventory[..])] {
                let (phones, nucleus) = diction(part, bank, Some(note), 48000);
                assert_eq!(nucleus, 1);
                assert!(phones.starts_with(attack));
            }
        }
    }

    #[test]
    fn score_keeps_rests_holds_velocity_and_the_drawn_bend() {
        let line = Lyrics::read(
            &json!({"lyrics":"[L AA] +","vibrato_cents":0,"expression":{"notes":{"1":{"pitch_cents":[-100,-75,-50,-25,0,0,0,0,0]}}}}),
            None,
        )
        .unwrap();
        let mut notes = [Note::new("".into(), 69, 4800, 28800), Note::new("".into(), 72, 28800, 52800)];
        notes[0].gain = 0.6;
        let score = score(&line, &mut notes, 48000, &[]).unwrap();
        assert!(score.notes[0].gain < score.notes[1].gain);
        let meta = score.soulx();
        assert_eq!(meta[0]["note_type"], "1 2 3");
        assert_eq!(meta[0]["phoneme"], "<SP> en_L-AA1 en_AA1");
        let hz = meta[0]["f0"].as_str().unwrap().split_whitespace().map(|s| s.parse::<f32>().unwrap()).collect::<Vec<_>>();
        assert_eq!(hz.len(), 55);
        assert!(hz[..5].iter().all(|v| *v == 0.));
        assert!(hz[5] < hz[20] && hz[20] < hz[30] && hz[30] < hz[40]);
    }

    #[test]
    fn register_transposes_the_singer_and_pitch_curve_together() {
        let mut line =
            Lyrics::read(&json!({"lyrics":"three +","vibrato_cents":16,"expression":{"notes":{"1":{"pitch_cents":[-50,-12,0,0,3,5,9,6,0]}}}}), None)
                .unwrap();
        let notes = [Note::new("".into(), 69, 0, 24000), Note::new("".into(), 72, 24000, 48000)];
        let original = score(&line, &mut notes.clone(), 48000, &[]).unwrap();
        line.expression.register = -12;
        let lower = score(&line, &mut notes.clone(), 48000, &[]).unwrap();
        for (low, high) in lower.notes.iter().zip(&original.notes) {
            assert_eq!(low.pitch + 12, high.pitch);
            assert_eq!(low.hz.len(), high.hz.len());
            assert!(low.hz.iter().zip(&high.hz).all(|(a, b)| (a * 2. - b).abs() < 0.01));
        }
        assert_eq!(lower.soulx()[0]["note_pitch"], "57 60");
    }

    #[test]
    fn failed_or_misaligned_audio_is_never_used_as_a_take() {
        assert!(level(vec![0.1; 1024]).is_err());
        assert!(level(vec![0., f32::NAN]).is_err());
        assert!(finish(vec![0.1, -0.1], 48000, 48000).is_err());
        let samples = finish((0..24000).map(|i| (i as f32 * 0.1).sin()).collect(), 48000, 24001).unwrap();
        assert_eq!(samples.len(), 24001);
        assert_eq!(samples[24000], 0.);
    }
}
