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
    let entry = Entry { file, offset: timing()?, fixed: timing()?, cutoff: timing()?, lead: timing()?, overlap: timing()? };
    if entry.offset < 0.0 || entry.fixed < 0.0 {
        return Err("negative sample offset or fixed length".into());
    }
    Ok((alias, entry))
}

pub(crate) fn parse(bytes: &[u8]) -> Result<HashMap<String, Entry>, String> {
    let mut entries = HashMap::new();
    for (index, line) in text(bytes)?.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with([';', '#']) {
            continue;
        }
        let (alias, entry) = record(line).map_err(|e| format!("oto.ini line {}: {e}", index + 1))?;
        entries.entry(alias).or_insert(entry);
    }
    if entries.is_empty() {
        return Err("No samples in oto.ini".into());
    }
    Ok(entries)
}
