//! Offline vocal rendering. Only the final placement mutates the session.
#[cfg(test)]
mod tests;
use super::{CommandSpec, MAX_POSITION, always, bad, clip_id, position_param, str_param};
use crate::{Engine, EngineError, Result, cmd, io};
use craft_audio::{AudioBuffer, DecodeOptions};
use serde_json::{Value, json};
use soundcraft_model::{ClipContent, FileFormat, SourceAudio};
use soundcraft_vocal::{MAX_NOTES, Note};
use std::path::Path;
use std::sync::Arc;

const ID: &str = "vocal.render";
const MAX_SCORE: u64 = 2 << 20;
const MAX_BANK: u64 = 8 << 20;
const MAX_WAV: u64 = 64 << 20;
const MAX_SAMPLE_VALUES: usize = 12_000_000;

pub fn specs() -> Vec<CommandSpec> {
    vec![cmd!(
        "vocal.render",
        "Render Vocal...",
        ["File", "Import"],
        None,
        "{oto, ust, at?} or {oto, clip, aliases: [string], at?}: render a UST score or the visible notes in a monophonic MIDI clip with an oto.ini voicebank to a new audio track. Supply a single repeating alias or one exact alias per sung note. Returns track, clip, source, notes, start, frames, preroll.",
        always,
        render
    )]
}

fn midi_score(e: &Engine, p: &Value) -> Result<(Vec<Note>, i64)> {
    let session = e.session();
    let id = clip_id(p, ID)?;
    let (_, clip) = session.find_clip(id).ok_or_else(|| bad(ID, "no such clip"))?;
    let ClipContent::Midi { sequence } = &clip.content else {
        return Err(bad(ID, "expected a MIDI clip"));
    };
    let aliases = p.get("aliases").and_then(Value::as_array).ok_or_else(|| bad(ID, "expected an array of aliases"))?;
    if aliases.is_empty() || aliases.len() > MAX_NOTES {
        return Err(bad(ID, format!("expected 1–{MAX_NOTES} aliases")));
    }
    let sr = session.sample_rate;
    let base = session.tempo.samples_to_ticks(clip.start, sr);
    let offset = |tick: i64| session.tempo.tick_to_samples(base.saturating_add(tick), sr).saturating_sub(clip.start).clamp(0, clip.length) as usize;
    let mut notes = Vec::with_capacity(aliases.len());
    for n in &sequence.notes {
        let (start, end) = (offset(n.start), offset(n.end()));
        if start >= end {
            continue;
        }
        if notes.len() == MAX_NOTES {
            return Err(bad(ID, format!("at most {MAX_NOTES} notes per take")));
        }
        let alias = aliases
            .get(if aliases.len() == 1 { 0 } else { notes.len() })
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && s.len() <= 1024)
            .ok_or_else(|| bad(ID, "expected a sample alias of 1–1024 bytes for each visible MIDI note"))?;
        let mut note = Note::new(alias.into(), n.pitch, start, end);
        note.gain = f64::from(n.velocity) / 100.0;
        notes.push(note);
    }
    if notes.is_empty() {
        return Err(bad(ID, "the selected MIDI clip has no visible notes"));
    }
    if aliases.len() != 1 && notes.len() != aliases.len() {
        return Err(bad(ID, "supply one alias per visible MIDI note"));
    }
    Ok((notes, clip.start))
}

fn sample(root: &Path, file: &str, rate: u32) -> Result<Vec<f32>> {
    let bytes = io::read_bounded_inside(&root.join(file), root, MAX_WAV)?;
    let options = DecodeOptions::default().with_max_samples(MAX_SAMPLE_VALUES as u64);
    let (info, buf) = craft_audio::decode_with(&bytes, Some("wav"), &options).map_err(|err| EngineError::Io(format!("{file}: {err}")))?;
    if FileFormat::of(&info) != FileFormat::Wav || buf.channels.is_empty() {
        return Err(bad(ID, format!("{file}: expected a WAV sample")));
    }
    let buf = io::at_rate(buf, rate, MAX_SAMPLE_VALUES).map_err(|err| bad(ID, format!("{file}: {}", err.message("sample is too large"))))?;
    let count = buf.channels.len() as f32;
    let mut channels = buf.channels.into_iter();
    let mut mono = channels.next().ok_or_else(|| bad(ID, "sample has no channels"))?;
    for channel in channels {
        for (out, v) in mono.iter_mut().zip(channel) {
            *out += v;
        }
    }
    for v in &mut mono {
        *v /= count;
    }
    Ok(mono)
}

/// Immutable inputs for the worker. MIDI timing is resolved against the current
/// tempo map before leaving the UI thread. A changed score invalidates the take.
#[derive(PartialEq)]
pub struct VocalRequest {
    rate: u32,
    at: i64,
    oto: String,
    score: Score,
}

#[derive(PartialEq)]
enum Score {
    Ust(String),
    Midi(Vec<Note>),
}

pub struct PreparedVocal {
    request: VocalRequest,
    start: i64,
    preroll: usize,
    notes: usize,
    audio: Arc<SourceAudio>,
}

pub fn vocal_request(e: &Engine, p: &Value) -> Result<VocalRequest> {
    let rate = e.session().sample_rate.hz();
    let oto = str_param(p, "oto").ok_or_else(|| bad(ID, "expected an oto.ini path"))?;
    crate::file_access::check_read(oto).map_err(EngineError::Io)?;
    let (score, origin) = match (p.get("ust"), p.get("clip")) {
        (Some(Value::String(path)), None) if p.get("aliases").is_none() => {
            crate::file_access::check_read(path).map_err(EngineError::Io)?;
            (Score::Ust(path.clone()), e.session().edit.selection.start)
        }
        (None, Some(_)) => {
            let (notes, origin) = midi_score(e, p)?;
            (Score::Midi(notes), origin)
        }
        _ => return Err(bad(ID, "supply either ust or a MIDI clip with aliases")),
    };
    let at = position_param(e, ID, p, "at")?.unwrap_or(origin);
    if !(0..=MAX_POSITION).contains(&at) {
        return Err(bad(ID, "expected a nonnegative score position within the timeline"));
    }
    Ok(VocalRequest { rate, at, oto: oto.into(), score })
}

impl VocalRequest {
    /// Load audio and compute the take and peaks without mutable session state.
    pub fn prepare(self) -> Result<PreparedVocal> {
        let (rate, at) = (self.rate, self.at);
        let ust;
        let notes = match &self.score {
            Score::Ust(path) => {
                let bytes = io::read_interchange_file(Path::new(path), MAX_SCORE)?;
                ust = soundcraft_vocal::read_ust(&bytes, rate).map_err(|err| bad(ID, err))?;
                &ust
            }
            Score::Midi(notes) => notes,
        };
        let path = io::canonical_path(&self.oto)?;
        let root = path.parent().ok_or_else(|| bad(ID, "expected an oto.ini file"))?;
        let bank = io::read_bounded_inside(&path, root, MAX_BANK)?;
        let take = soundcraft_vocal::render(notes, &bank, rate, usize::try_from(at).unwrap_or(usize::MAX), |file| {
            sample(root, file, rate).map_err(|err| err.to_string())
        })
        .map_err(|err| bad(ID, err))?;
        let start = at - take.preroll as i64;
        if start.saturating_add(take.samples.len() as i64) > MAX_POSITION {
            return Err(bad(ID, "render extends past the end of the timeline"));
        }
        let audio = AudioBuffer { sample_rate: rate, channels: vec![take.samples] };
        Ok(PreparedVocal { start, preroll: take.preroll, notes: notes.len(), request: self, audio: Arc::new(SourceAudio::new(audio)) })
    }
}

fn render(e: &mut Engine, p: &Value) -> Result<Value> {
    let request = vocal_request(e, p)?;
    let take = match e.prepared_vocal.take() {
        Some(v) if v.request == request => v,
        Some(_) => return Err(bad(ID, "the vocal score changed during rendering. Render again to use the current notes")),
        None => request.prepare()?,
    };
    let mut result = io::place_import(e, "Vocal.wav", (FileFormat::Wav, 0), take.audio, None, None, take.start)?;
    result["start"] = json!(take.start);
    result["notes"] = json!(take.notes);
    result["preroll"] = json!(take.preroll);
    Ok(result)
}
