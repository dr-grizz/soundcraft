//! Offline singing synthesis. The host supplies mono WAV samples at the session
//! rate, owns file access, and publishes only fully rendered takes.
mod bank;
mod score;
mod synthesis;
#[cfg(test)]
mod tests;

pub use score::{MAX_NOTES, Note, read_ust};

use andromeda_wavtool::{EnvelopePoint, mix_segment};
use bank::Entry;
use std::collections::HashMap;

/// Bound decoded audio and the output separately. A long silent gap counts
/// toward the output budget, just as it would in a continuous audio recording.
const MAX_FRAMES: usize = 32_000_000;
const MAX_NOTE_SECONDS: usize = 30;

pub struct Take {
    pub samples: Vec<f32>,
    /// Frames before the host's requested downbeat, for an initial consonant.
    pub preroll: usize,
}

struct Segment<'a> {
    note: &'a Note,
    entry: &'a Entry,
    start: usize,
    end: usize,
    fade_in: usize,
    fade_out: usize,
}

fn frames(ms: f64, rate: u32) -> usize {
    (ms * f64::from(rate) / 1000.0).round() as usize
}

fn plan<'a>(notes: &'a [Note], bank: &'a HashMap<String, Entry>, rate: u32, available: usize) -> Result<(Vec<Segment<'a>>, usize), String> {
    let mut segments: Vec<Segment<'_>> = Vec::with_capacity(notes.len());
    let mut preroll = 0;
    let fade = frames(4.0, rate);
    for note in notes {
        let entry = bank.get(&note.alias).ok_or_else(|| format!("No sample for alias '{}' in oto.ini", note.alias))?;
        if note.end > MAX_FRAMES || note.start >= note.end || note.end - note.start > rate as usize * MAX_NOTE_SECONDS {
            return Err(format!("Invalid timing for '{}' (max {MAX_NOTE_SECONDS} seconds per note, {MAX_FRAMES} frames per take)", note.alias));
        }
        if !(24..=108).contains(&note.pitch) || !(0.0..=2.0).contains(&note.gain) {
            return Err(format!("'{}' needs MIDI pitch 24–108 and gain 0–2", note.alias));
        }
        let lead_ms = note.lead.unwrap_or(entry.lead);
        let overlap_ms = note.overlap.unwrap_or(entry.overlap);
        if !lead_ms.is_finite() || !overlap_ms.is_finite() {
            return Err(format!("Invalid timing override for '{}'", note.alias));
        }
        let mut lead = frames(lead_ms, rate).min(rate as usize);
        let mut fade_in = fade;
        if let Some(prev) = segments.last_mut() {
            if prev.note.end > note.start {
                return Err("Vocal notes must be monophonic and in chronological order".into());
            }
            let gap = note.start - prev.note.end;
            // Reserve at least half the previous syllable. Trim its release to the
            // next attack, using the next oto overlap for both sides of the join.
            lead = lead.min(gap + (prev.note.end - prev.note.start) / 2);
            if gap < lead {
                let overlap = frames(overlap_ms.abs(), rate).min(lead - gap);
                let join = note.start + preroll - lead;
                if overlap_ms < 0.0 {
                    prev.end = join.saturating_sub(overlap).max(prev.start + 1);
                } else {
                    prev.end = join + overlap;
                    fade_in = overlap.max(1);
                    prev.fade_out = fade_in;
                }
            }
        } else {
            preroll = lead.saturating_sub(note.start).min(available);
        }
        let start = (note.start + preroll).saturating_sub(lead);
        segments.push(Segment { note, entry, start, end: note.end + preroll, fade_in, fade_out: fade });
    }
    Ok((segments, preroll))
}

impl Segment<'_> {
    fn synthesize(&self, audio: &[f32], rate: u32, preroll: usize) -> Result<Vec<f32>, String> {
        let from = frames(self.entry.offset, rate);
        // A negative cutoff specifies the usable duration from the offset.
        let cutoff = frames(self.entry.cutoff.abs(), rate);
        let to = if self.entry.cutoff < 0.0 { from.saturating_add(cutoff).min(audio.len()) } else { audio.len().saturating_sub(cutoff) };
        let slice = audio.get(from..to).filter(|s| !s.is_empty()).ok_or("offset and cutoff leave no audio")?;
        let lead = self.note.start + preroll - self.start;
        synthesis::sing(slice, frames(self.entry.fixed, rate), rate, self.note, self.end - self.start, lead)
    }

    fn mix(&self, output: &mut [f32], samples: &mut [f32], rate: u32) {
        let ms = 1000.0 / f64::from(rate);
        let end = samples.len().saturating_sub(1);
        let fade_in = self.fade_in.min(end / 2);
        let release = end - self.fade_out.min(end / 2);
        let gain = self.note.gain;
        let envelope = [(0, 0.), (fade_in, gain), ((fade_in + release) / 2, gain), (release, gain), (end, 0.)]
            .map(|(frame, level)| EnvelopePoint::new(frame as f64 * ms, level));
        mix_segment(output, samples, self.start, rate, 0.0, &envelope);
    }
}

/// Render a complete monophonic take. The sample loader may be called once per
/// distinct WAV. No disk access, decoding, or synthesis runs on the audio callback.
pub fn render(
    notes: &[Note],
    oto: &[u8],
    rate: u32,
    available_preroll: usize,
    mut load: impl FnMut(&str) -> Result<Vec<f32>, String>,
) -> Result<Take, String> {
    if !(8000..=384000).contains(&rate) || notes.is_empty() || notes.len() > MAX_NOTES {
        return Err(format!("Expected 1–{MAX_NOTES} notes at 8–384 kHz"));
    }
    let bank = bank::parse(oto)?;
    let (segments, preroll) = plan(notes, &bank, rate, available_preroll)?;
    let mut samples = vec![0.0; notes[notes.len() - 1].end + preroll];
    let mut cache = HashMap::new();
    let mut remaining = MAX_FRAMES;
    for segment in segments {
        let file = segment.entry.file.as_str();
        if let std::collections::hash_map::Entry::Vacant(slot) = cache.entry(file) {
            let input = load(file)?;
            remaining = remaining.checked_sub(input.len()).ok_or("Voicebank sample budget exceeded for this take")?;
            if !input.iter().all(|v| v.is_finite()) {
                return Err(format!("{file}: non-finite audio"));
            }
            slot.insert(input);
        }
        let mut syllable = segment.synthesize(&cache[file], rate, preroll).map_err(|err| format!("{} ({file}): {err}", segment.note.alias))?;
        segment.mix(&mut samples, &mut syllable, rate);
    }
    if !samples.iter().all(|v| v.is_finite()) {
        return Err("Non-finite vocal output".into());
    }
    Ok(Take { samples, preroll })
}
