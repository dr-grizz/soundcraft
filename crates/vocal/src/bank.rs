//! Classic oto.ini sample names and timings. See https://openutau.com/Voicebank-development/
//! and https://utau.wikidot.com/tutorials:cv-otoing-guide-by-kiyoteru.
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Component, Path};

pub(crate) fn text(bytes: &[u8]) -> Result<Cow<'_, str>, String> {
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    if let Ok(s) = std::str::from_utf8(bytes) {
        return Ok(Cow::Borrowed(s));
    }
    encoding_rs::SHIFT_JIS.decode_without_bom_handling_and_without_replacement(bytes).ok_or_else(|| "Expected UTF-8 or Shift-JIS text".into())
}

#[derive(Debug)]
pub(crate) struct Entry {
    pub layer: Option<Layer>,
    pub file: String,
    pub offset: f64,
    pub fixed: f64,
    pub cutoff: f64,
    pub lead: f64,
    pub overlap: f64,
}

fn record(line: &str) -> Result<(String, Entry), String> {
    let (file, values) = line.split_once('=').ok_or("expected file.wav=alias,timings")?;
    let file = file.trim().replace('\\', "/");
    let path = Path::new(&file);
    if file.contains(':')
        || path.components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
        || !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
    {
        return Err("expected a relative WAV path inside the voicebank".into());
    }
    let mut fields = values.split(',').map(str::trim);
    let alias = fields.next().filter(|s| !s.is_empty()).or_else(|| path.file_stem()?.to_str()).ok_or("missing alias")?.to_owned();
    let mut timing = || match fields.next() {
        Some("") => Ok(0.0),
        Some(s) => s.parse::<f64>().ok().filter(|x| x.is_finite()).ok_or("invalid timing"),
        None => Err("expected five timing fields"),
    };
    let entry = Entry { layer: None, file, offset: timing()?, fixed: timing()?, cutoff: timing()?, lead: timing()?, overlap: timing()? };
    if entry.offset < 0.0 || entry.fixed < 0.0 {
        return Err("negative sample offset or fixed length".into());
    }
    Ok((alias, entry))
}

/// A comment directive groups classic oto lines by recorded MIDI pitch and
/// velocity. Untagged banks retain the first entry for a duplicate alias.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Layer {
    pub pitch: u8,
    pub velocity: u8,
}

impl Layer {
    fn parse(value: &str) -> Option<Self> {
        let (pitch, velocity) = value.split_once(',')?;
        let pitch = pitch.trim().parse().ok()?;
        let velocity = velocity.trim().parse().ok()?;
        (pitch <= 127 && (1..=127).contains(&velocity)).then_some(Self { pitch, velocity })
    }
}

pub struct Voicebank {
    entries: HashMap<String, Vec<Entry>>,
}

impl Voicebank {
    pub(crate) fn contains_key(&self, alias: &str) -> bool {
        self.entries.contains_key(alias)
    }

    pub(crate) fn has_attack(&self, alias: &str) -> bool {
        self.entries.get(alias).is_some_and(|list| list.iter().all(|e| e.fixed > 0. || e.lead > 0.))
    }

    pub(crate) fn select(&self, alias: &str, note: &crate::Note) -> Option<&Entry> {
        self.entries.get(alias)?.iter().min_by_key(|entry| match entry.layer {
            Some(l) => (l.pitch.abs_diff(note.pitch), l.velocity.abs_diff(note.velocity), l.pitch, l.velocity),
            None => (u8::MAX, u8::MAX, 0, 0),
        })
    }

    /// Uses the same lookup as timing, decoding, consonants and synthesis.
    pub fn layer(&self, alias: &str, note: &crate::Note) -> Option<Layer> {
        self.select(alias, note)?.layer
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let mut entries = HashMap::<String, Vec<Entry>>::new();
        let mut layer = None;
        for (index, line) in text(bytes)?.lines().enumerate() {
            let line = line.trim();
            if let Some(value) = line.strip_prefix("#soundcraft-layer=") {
                layer = Some(Layer::parse(value).ok_or_else(|| format!("oto.ini line {}: expected layer pitch 0–127, velocity 1–127", index + 1))?);
                continue;
            }
            if line.is_empty() || line.starts_with([';', '#']) {
                continue;
            }
            let (alias, mut entry) = record(line).map_err(|e| format!("oto.ini line {}: {e}", index + 1))?;
            let choices = entries.entry(alias).or_default();
            if choices.iter().any(|e| e.layer == layer) {
                if layer.is_some() {
                    return Err(format!("oto.ini line {}: duplicate alias in layer", index + 1));
                }
                continue;
            }
            if choices.len() >= 128 {
                return Err(format!("oto.ini line {}: at most 128 recordings per alias", index + 1));
            }
            entry.layer = layer;
            choices.push(entry);
        }
        if entries.is_empty() {
            return Err("No samples in oto.ini".into());
        }
        Ok(Self { entries })
    }
}
