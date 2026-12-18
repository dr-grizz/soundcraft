//! Offline vocal rendering. Only the final placement mutates the session.
mod lyrics;
#[cfg(test)]
mod tests;
use super::{CommandSpec, MAX_POSITION, always, bad, clip_id, position_param, str_param};
use crate::{Engine, EngineError, Result, cmd, io};
use craft_audio::{AudioBuffer, DecodeOptions};
pub use lyrics::{Lyrics, saved_lyrics};
use serde_json::{Value, json};
use soundcraft_model::{ClipContent, ClipId, FileFormat, Session, SourceAudio};
pub use soundcraft_vocal::{DEFAULT_GLIDE_MS, Expression, NoteExpression, NoteVibrato, Syllable, Tone, pronounce};
use soundcraft_vocal::{MAX_NOTES, Note};
use std::path::Path;
use std::sync::Arc;

const ID: &str = "vocal.render";
const MAX_SCORE: u64 = 2 << 20;
const MAX_BANK: u64 = 8 << 20;
const MAX_WAV: u64 = 64 << 20;
const MAX_SAMPLE_VALUES: usize = 12_000_000;

pub fn specs() -> Vec<CommandSpec> {
    let mut list = lyrics::specs();
    list.push(cmd!(
        "vocal.render",
        "Render Vocal...",
        ["File", "Import"],
        None,
        "{oto, ust} or {oto, clip, lyrics?, overrides?, vibrato_cents?, expression?} or {oto, clip, aliases: [string]}. Render a UST, English line or exact aliases. Defaults to saved lyrics. Optional at and transition_ms (0..160). English lines are saved with the take.",
        always,
        render
    ));
    list
}

pub fn vocal_notes(session: &Session, id: ClipId) -> Result<(Vec<Note>, i64)> {
    let (_, clip) = session.find_clip(id).ok_or_else(|| bad(ID, "no such clip"))?;
    let ClipContent::Midi { sequence } = &clip.content else {
        return Err(bad(ID, "expected a MIDI clip"));
    };
    let sr = session.sample_rate;
    let base = session.tempo.samples_to_ticks(clip.start, sr);
    let offset = |tick: i64| session.tempo.tick_to_samples(base.saturating_add(tick), sr).saturating_sub(clip.start).clamp(0, clip.length) as usize;
    let mut notes = Vec::new();
    for n in &sequence.notes {
        let (start, end) = (offset(n.start), offset(n.end()));
        if start >= end {
            continue;
        }
        if notes.len() == MAX_NOTES {
            return Err(bad(ID, format!("at most {MAX_NOTES} notes per take")));
        }
        if notes.last().is_some_and(|last: &Note| last.end > start) {
            return Err(bad(ID, "vocal notes must be monophonic and in chronological order"));
        }
        let mut note = Note::new(String::new(), n.pitch, start, end);
        note.gain = f64::from(n.velocity) / 100.0;
        note.velocity = n.velocity;
        notes.push(note);
    }
    if notes.is_empty() {
        return Err(bad(ID, "the selected MIDI clip has no visible notes"));
    }
    Ok((notes, clip.start))
}

fn assign_aliases(notes: &mut [Note], raw: &Value) -> Result<()> {
    let aliases = raw.as_array().ok_or_else(|| bad(ID, "expected an array of aliases"))?;
    if aliases.len() != 1 && notes.len() != aliases.len() {
        return Err(bad(ID, "supply one alias per visible MIDI note or one repeating alias"));
    }
    for (i, note) in notes.iter_mut().enumerate() {
        let alias = aliases[if aliases.len() == 1 { 0 } else { i }]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 1024)
            .ok_or_else(|| bad(ID, "expected aliases of 1–1024 bytes"))?;
        note.alias = alias.into();
    }
    Ok(())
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
    transition_ms: u32,
    line: Option<Line>,
}

#[derive(PartialEq)]
struct Line {
    clip: ClipId,
    previous: Option<Lyrics>,
    current: Lyrics,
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
    approximated: usize,
    audio: Arc<SourceAudio>,
}

pub fn vocal_request(e: &Engine, p: &Value) -> Result<VocalRequest> {
    let rate = e.session().sample_rate.hz();
    let oto = str_param(p, "oto").ok_or_else(|| bad(ID, "expected an oto.ini path"))?;
    crate::file_access::check_read(oto).map_err(EngineError::Io)?;
    let mut line = None;
    let english = p.get("lyrics").is_some() || p.get("overrides").is_some() || p.get("vibrato_cents").is_some() || p.get("expression").is_some();
    let (score, origin) = match (p.get("ust"), p.get("clip")) {
        (Some(Value::String(path)), None) if !english && p.get("aliases").is_none() => {
            crate::file_access::check_read(path).map_err(EngineError::Io)?;
            (Score::Ust(path.clone()), e.session().edit.selection.start)
        }
        (None, Some(_)) => {
            let id = clip_id(p, ID)?;
            let (mut notes, origin) = vocal_notes(e.session(), id)?;
            if let Some(aliases) = p.get("aliases") {
                if english {
                    return Err(bad(ID, "use lyrics or aliases, not both"));
                }
                assign_aliases(&mut notes, aliases)?;
            } else {
                let previous = saved_lyrics(e.session(), id);
                let current = Lyrics::read(p, previous.as_ref())?;
                line = Some(Line { clip: id, previous, current });
            }
            (Score::Midi(notes), origin)
        }
        _ => return Err(bad(ID, "supply either ust or a MIDI clip")),
    };
    let at = position_param(e, ID, p, "at")?.unwrap_or(origin);
    if !(0..=MAX_POSITION).contains(&at) {
        return Err(bad(ID, "expected a nonnegative score position within the timeline"));
    }
    let transition_ms = lyrics::transition(p, line.as_ref().map_or(DEFAULT_GLIDE_MS, |l| l.current.transition_ms))?;
    Ok(VocalRequest { rate, at, oto: oto.into(), score, line, transition_ms })
}

impl VocalRequest {
    /// Load audio and compute the take and peaks without mutable session state.
    pub fn prepare(self) -> Result<PreparedVocal> {
        let (rate, at) = (self.rate, self.at);
        let mut notes = match &self.score {
            Score::Ust(path) => {
                let bytes = io::read_interchange_file(Path::new(path), MAX_SCORE)?;
                soundcraft_vocal::read_ust(&bytes, rate).map_err(|err| bad(ID, err))?
            }
            Score::Midi(notes) => notes.clone(),
        };
        let path = io::canonical_path(&self.oto)?;
        let root = path.parent().ok_or_else(|| bad(ID, "expected an oto.ini file"))?;
        let bank = io::read_bounded_inside(&path, root, MAX_BANK)?;
        let approximated = match &self.line {
            Some(line) => line.current.apply(&mut notes, &bank, rate)?,
            None => 0,
        };
        let take =
            soundcraft_vocal::render_with_transition(&notes, &bank, rate, usize::try_from(at).unwrap_or(usize::MAX), self.transition_ms, |file| {
                sample(root, file, rate).map_err(|err| err.to_string())
            })
            .map_err(|err| bad(ID, err))?;
        let start = at - take.preroll as i64;
        if start.saturating_add(take.samples.len() as i64) > MAX_POSITION {
            return Err(bad(ID, "render extends past the end of the timeline"));
        }
        let audio = AudioBuffer { sample_rate: rate, channels: vec![take.samples] };
        Ok(PreparedVocal { start, approximated, preroll: take.preroll, notes: notes.len(), request: self, audio: Arc::new(SourceAudio::new(audio)) })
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
    if let Some(line) = take.request.line {
        line.current.store(e, line.clip)?;
        result["approximated"] = json!(take.approximated);
    }
    result["transition_ms"] = json!(take.request.transition_ms);
    result["start"] = json!(take.start);
    result["notes"] = json!(take.notes);
    result["preroll"] = json!(take.preroll);
    Ok(result)
}
