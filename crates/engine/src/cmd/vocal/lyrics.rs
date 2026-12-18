//! Clip-scoped English lines use SoundCraft's existing key=value session text
//! convention (also used by score titles). Store a bounded JSON value so lyrics
//! survive save, undo and reopen without a sidecar or any voicebank paths.
use super::{CommandSpec, Engine, MAX_NOTES, Note, Result, Value, always, bad, clip_id, cmd, io, json};
use serde::{Deserialize, Serialize};
use soundcraft_model::{ClipContent, ClipId, Session};
use soundcraft_vocal::{DEFAULT_GLIDE_MS, Expression, Syllable, pronounce, resolve_english};
use std::path::Path;

// Worst case includes all 4096 note curves, both overrides and escaped aliases.
const MAX_LINE_BYTES: usize = 2 * 1024 * 1024;
const EDIT: &str = "vocal.lyrics";
const PREVIEW: &str = "vocal.preview";

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "vocal.lyrics",
            "Edit Lyrics",
            [],
            None,
            "{clip, lyrics?, overrides?: [alias or empty string per note], transition_ms?: 0..160, vibrato_cents?: 0..60, expression?: {register?: -12..12 semitones, tone?, notes?}}. Save a MIDI line or update its controls. Notes use one-based keys, nine pitch_cents points, optional tone {formant, breathiness} and vibrato {depth_cents, rate_hz, start_pct}. Empty lyrics clear the line.",
            always,
            edit
        ),
        cmd!(query "vocal.preview","Preview Pronunciation",[],None,"{clip, lyrics?, overrides?, oto?, expression?, diffsinger?, soulx?, convert?}. Inspect English syllables, MIDI pitch and sung_pitch after the register shift without rendering. With oto, report samples, selected pitch/velocity layers, approximations and missing aliases.",always,preview),
    ]
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lyrics {
    pub lyrics: String,
    #[serde(default)]
    pub overrides: Vec<String>,
    pub transition_ms: u32,
    #[serde(default)]
    pub vibrato_cents: u32,
    #[serde(default)]
    pub expression: Expression,
}

fn key(clip: ClipId) -> String {
    format!("vocal.lyrics.{}=", clip.0)
}

pub fn saved_lyrics(session: &Session, clip: ClipId) -> Option<Lyrics> {
    let k = key(clip);
    let raw = session.edit.flags.range(k.clone()..).next()?.strip_prefix(&k)?;
    if raw.len() > MAX_LINE_BYTES {
        return None;
    }
    let data: Lyrics = serde_json::from_str(raw).ok()?;
    data.validate().ok()?;
    Some(data)
}

pub(super) fn transition(p: &Value, default: u32) -> Result<u32> {
    match p.get("transition_ms") {
        None => Ok(default),
        Some(v) => v.as_u64().filter(|n| *n <= 160).map(|n| n as u32).ok_or_else(|| bad(super::ID, "transition_ms must be an integer from 0 to 160")),
    }
}

impl Lyrics {
    fn validate(&self) -> Result<()> {
        if self.lyrics.len() > 32768
            || self.transition_ms > 160
            || self.vibrato_cents > 60
            || self.overrides.len() > MAX_NOTES
            || self.overrides.iter().any(|s| s.len() > 1024)
            || self.overrides.iter().map(String::len).sum::<usize>() > 65536
        {
            return Err(bad(EDIT, "Use up to 32 KiB of lyrics, 64 KiB of overrides and 160 ms of transition"));
        }
        self.expression.validate(MAX_NOTES).map_err(|e| bad(EDIT, e))
    }

    pub(super) fn read(p: &Value, saved: Option<&Self>) -> Result<Self> {
        let mut line = if let Some(value) = p.get("lyrics") {
            Self {
                lyrics: value.as_str().ok_or_else(|| bad(EDIT, "expected English lyrics"))?.trim().to_string(),
                overrides: Vec::new(),
                transition_ms: saved.map_or(DEFAULT_GLIDE_MS, |s| s.transition_ms),
                vibrato_cents: saved.map_or(18, |s| s.vibrato_cents),
                expression: saved.map(|s| s.expression.clone()).unwrap_or_default(),
            }
        } else {
            saved.cloned().ok_or_else(|| bad(EDIT, "enter lyrics or provide sample aliases"))?
        };
        line.transition_ms = transition(p, line.transition_ms)?;
        if let Some(depth) = p.get("vibrato_cents") {
            line.vibrato_cents =
                depth.as_u64().filter(|n| *n <= 60).ok_or_else(|| bad(EDIT, "vibrato_cents must be an integer from 0 to 60"))? as u32;
        }
        if let Some(data) = p.get("expression") {
            line.expression = serde_json::from_value(data.clone()).map_err(|err| bad(EDIT, format!("Invalid expression: {err}")))?;
        }
        if let Some(raw) = p.get("overrides") {
            let list = raw.as_array().filter(|a| a.len() <= MAX_NOTES).ok_or_else(|| bad(EDIT, "expected one override slot per syllable"))?;
            line.overrides = list
                .iter()
                .map(|v| v.as_str().map(|s| s.trim().to_string()).ok_or_else(|| bad(EDIT, "expected alias strings")))
                .collect::<Result<_>>()?;
        }
        line.validate()?;
        Ok(line)
    }

    fn split(&self) -> Result<Vec<Syllable>> {
        let parts = pronounce(&self.lyrics).map_err(|err| bad(EDIT, err))?;
        if !self.overrides.is_empty() && self.overrides.len() != parts.len() {
            return Err(bad(EDIT, "supply one override per syllable, using an empty string for automatic pronunciation"));
        }
        Ok(parts)
    }

    pub(super) fn matched(&self, count: usize) -> Result<Vec<Syllable>> {
        self.expression.validate(count).map_err(|e| bad(EDIT, e))?;
        let parts = self.split()?;
        if parts.len() != count {
            return Err(bad(EDIT, format!("{} syllables for {count} notes. Match the counts or use + to extend a vowel.", parts.len())));
        }
        Ok(parts)
    }

    pub(super) fn apply(&self, notes: &mut [Note], bank: &[u8], rate: u32) -> Result<usize> {
        let parts = self.matched(notes.len())?;
        let sounds = resolve_english(bank, &parts, &self.overrides).map_err(|e| bad(super::ID, e))?;
        let mut approximate = 0;
        for (i, (note, sound)) in notes.iter_mut().zip(sounds).enumerate() {
            let sound = sound.map_err(|e| bad(super::ID, format!("Note {} ({}): {e}", i + 1, parts[i].word)))?;
            approximate += usize::from(sound.approximate);
            note.alias = sound.alias.clone();
            note.articulation = Some(sound);
            note.set_singing_vibrato(rate, self.vibrato_cents);
        }
        self.expression.apply(notes).map_err(|e| bad(super::ID, e))?;
        Ok(approximate)
    }

    pub(super) fn store(&self, e: &mut Engine, id: ClipId) -> Result<()> {
        let prefix = key(id);
        let value = serde_json::to_string(self).map_err(|err| bad(EDIT, err.to_string()))?;
        if value.len() > MAX_LINE_BYTES {
            return Err(bad(EDIT, "encoded lyric line too long"));
        }
        let flags = &mut e.session_mut().edit.flags;
        flags.retain(|f| !f.starts_with(&prefix));
        if !self.lyrics.is_empty() {
            flags.insert(format!("{prefix}{value}"));
        }
        Ok(())
    }
}

fn edit(e: &mut Engine, p: &Value) -> Result<Value> {
    let id = clip_id(p, EDIT)?;
    let line = Lyrics::read(p, saved_lyrics(e.session(), id).as_ref())?;
    if line.lyrics.is_empty() {
        if !e.session().find_clip(id).is_some_and(|(_, c)| matches!(c.content, ClipContent::Midi { .. })) {
            return Err(bad(EDIT, "expected a MIDI clip"));
        }
        line.store(e, id)?;
        return Ok(json!({"clip":id,"cleared":true}));
    }
    let (notes, _) = super::vocal_notes(e.session(), id)?;
    let count = line.matched(notes.len())?.len();
    for note in &notes {
        line.expression.sung_pitch(note.pitch).map_err(|e| bad(EDIT, e))?;
    }
    line.store(e, id)?;
    Ok(json!({"clip":id,"syllables":count}))
}

fn preview(e: &mut Engine, p: &Value) -> Result<Value> {
    let id = clip_id(p, PREVIEW)?;
    let (mut notes, _) = super::vocal_notes(e.session(), id)?;
    let line = Lyrics::read(p, saved_lyrics(e.session(), id).as_ref())?;
    let parts = line.split()?;
    let mut rows: Vec<_> = parts
        .iter()
        .enumerate()
        .map(|(i, part)| {
            json!({
                "word":part.word,"part":part.part,"parts":part.count,"phones":part.phones(),
                "pitch":notes.get(i).map(|n|n.pitch),"velocity":notes.get(i).map(|n|n.velocity),"held":part.held
            })
        })
        .collect();
    // Resolve sample layers against the actual singing range. Keep the
    // original MIDI pitch in the preview for editors and existing clients.
    line.expression.apply(&mut notes).map_err(|err| bad(PREVIEW, err))?;
    for (row, note) in rows.iter_mut().zip(&notes) {
        row["sung_pitch"] = json!(note.pitch);
    }
    let mut missing = 0;
    let mut approximated = 0;
    if p.get("diffsinger").is_some() || p.get("soulx").is_some() || p.get("convert").is_some() {
        #[cfg(not(any(unix, windows)))]
        return Err(bad(PREVIEW, "Neural vocals require the desktop app"));
        #[cfg(any(unix, windows))]
        {
            missing = super::voices::preview(p, &line, &parts, &notes, e.session().sample_rate.hz(), &mut rows)
                .map_err(|err| super::voices::operation(PREVIEW, err))?;
        }
    }
    if let Some(oto) = p.get("oto") {
        let path = Path::new(oto.as_str().ok_or_else(|| bad(PREVIEW, "expected an oto.ini path"))?);
        let bank = io::read_interchange_file(path, super::MAX_BANK)?;
        let bank = soundcraft_vocal::Voicebank::parse(&bank).map_err(|err| bad(PREVIEW, err))?;
        let sounds = bank.resolve_english(&parts, &line.overrides).map_err(|err| bad(PREVIEW, err))?;
        for (i, (row, sound)) in rows.iter_mut().zip(sounds).enumerate() {
            match sound {
                Ok(a) => {
                    let aliases = a.samples();
                    if let Some(note) = notes.get(i) {
                        let layers = aliases.iter().map(|alias| bank.layer(alias, note)).collect::<Vec<_>>();
                        if layers.iter().any(Option::is_some) {
                            row["layer"] = json!(bank.layer(&a.alias, note));
                            row["sample_layers"] = json!(layers);
                        }
                    }
                    row["samples"] = json!(aliases);
                    row["approximate"] = json!(a.approximate);
                    approximated += usize::from(a.approximate);
                }
                Err(message) => {
                    row["error"] = json!(message);
                    missing += 1;
                }
            }
        }
    }
    Ok(json!({"clip":id,"notes":notes.len(),"matches":notes.len()==parts.len(),"syllables":rows,"lyrics":line.lyrics,
        "overrides":line.overrides,"expression":line.expression,"transition_ms":line.transition_ms,"vibrato_cents":line.vibrato_cents,"missing":missing,"approximated":approximated}))
}
