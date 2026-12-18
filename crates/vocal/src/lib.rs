//! Offline singing synthesis. The host supplies mono WAV samples at the session
//! rate, owns file access, and publishes only fully rendered takes.
mod bank;
mod english;
mod expression;
pub use expression::{Expression, NoteExpression, NoteVibrato, Tone};
mod phones;
pub use english::{Syllable, pronounce};
pub use phones::{Articulation, resolve_english};
mod score;
mod synthesis;
#[cfg(test)]
mod tests;

pub use score::{MAX_NOTES, Note, read_ust};

use andromeda_wavtool::{EnvelopePoint, mix_segment};
use bank::Entry;
pub use bank::{Layer, Voicebank};
use std::f32::consts::FRAC_PI_2;
use synthesis::Glide;
mod articulation;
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
    glide: Glide,
}

fn frames(ms: f64, rate: u32) -> usize {
    (ms * f64::from(rate) / 1000.0).round() as usize
}

fn plan<'a>(notes: &'a [Note], bank: &'a Voicebank, rate: u32, available: usize, width: usize) -> Result<(Vec<Segment<'a>>, usize), String> {
    let mut segments: Vec<Segment<'_>> = Vec::with_capacity(notes.len());
    let mut preroll = 0;
    let fade = frames(4.0, rate);
    for note in notes {
        let entry = bank.select(&note.alias, note).ok_or_else(|| format!("No sample for alias '{}' in oto.ini", note.alias))?;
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
        let mut glide = Glide { width, ..Glide::default() };
        if let Some(prev) = segments.last_mut() {
            if prev.note.end > note.start {
                return Err("Vocal notes must be monophonic and in chronological order".into());
            }
            let gap = note.start - prev.note.end;
            if width > 0 && gap == 0 && overlap_ms >= 0.0 {
                let half = (f64::from(note.pitch) - f64::from(prev.note.pitch)) / 2.0;
                prev.glide.outgoing = half;
                glide.incoming = -half;
                // Unmarked vowel banks have no recorded pre-roll. Carry the previous
                // vowel briefly into the new one so the gain never drops to zero.
                if lead == 0 {
                    let overlap = (width / 2).min(frames(16.0, rate)).min((note.end - note.start) / 5).min((prev.note.end - prev.note.start) / 5);
                    prev.glide.extension = overlap;
                    prev.end += overlap;
                    prev.fade_out = overlap;
                    fade_in = overlap;
                }
            }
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
        // Leave room for a sung phrase to die away into a rest. Keep closing
        // consonants audible. A following overlap replaces this with its own fade.
        let fade_out = if let Some(art) = &note.articulation
            && entry.layer.is_some()
        {
            let release_ms = if art.after.is_empty() { 115. } else { 32. };
            frames(release_ms, rate).min((note.end - note.start) / 5)
        } else {
            fade
        };
        segments.push(Segment { note, entry, start, end: note.end + preroll, fade_in, fade_out, glide });
    }
    Ok((segments, preroll))
}

impl Segment<'_> {
    fn mix(&self, output: &mut [f32], samples: &mut [f32], rate: u32) {
        let ms = 1000.0 / f64::from(rate);
        let end = samples.len().saturating_sub(1);
        let fade_in = self.fade_in.min(end / 2);
        let release = end - self.fade_out.min(end / 2);
        let gain = self.note.gain;
        // Equal-power crossfades keep unrelated vowel samples from dipping at the join.
        for (i, x) in samples[..fade_in].iter_mut().enumerate() {
            *x *= (FRAC_PI_2 * i as f32 / fade_in as f32).sin();
        }
        let fade_out = end - release;
        for (i, x) in samples.iter_mut().rev().take(fade_out).enumerate() {
            *x *= (FRAC_PI_2 * i as f32 / fade_out as f32).sin();
        }
        let envelope = [0, fade_in, (fade_in + release) / 2, release, end].map(|frame| EnvelopePoint::new(frame as f64 * ms, gain));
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
    load: impl FnMut(&str) -> Result<Vec<f32>, String>,
) -> Result<Take, String> {
    render_with_transition(notes, oto, rate, available_preroll, DEFAULT_GLIDE_MS, load)
}

pub const DEFAULT_GLIDE_MS: u32 = 64;

pub fn render_with_transition(
    notes: &[Note],
    oto: &[u8],
    rate: u32,
    available_preroll: usize,
    glide_ms: u32,
    mut load: impl FnMut(&str) -> Result<Vec<f32>, String>,
) -> Result<Take, String> {
    if !(8000..=384000).contains(&rate) || notes.is_empty() || notes.len() > MAX_NOTES {
        return Err(format!("Expected 1–{MAX_NOTES} notes at 8–384 kHz"));
    }
    let bank = Voicebank::parse(oto)?;
    if glide_ms > 160 {
        return Err("Transition must be between 0 and 160 ms".into());
    }
    let (segments, preroll) = plan(notes, &bank, rate, available_preroll, frames(f64::from(glide_ms) / 2.0, rate))?;
    let mut samples = vec![0.0; notes[notes.len() - 1].end + preroll];
    let mut cache = HashMap::new();
    let mut remaining = MAX_FRAMES;
    for segment in segments {
        let extras = segment.note.articulation.iter().flat_map(|a| a.before.iter().chain(&a.after));
        for alias in std::iter::once(segment.note.alias.as_str()).chain(extras.map(|p| p.alias.as_str())) {
            let file = bank.select(alias, segment.note).ok_or_else(|| format!("Missing alias '{alias}'"))?.file.as_str();
            if let std::collections::hash_map::Entry::Vacant(slot) = cache.entry(file) {
                let input = load(file)?;
                remaining = remaining.checked_sub(input.len()).ok_or("Voicebank sample budget exceeded for this take")?;
                if !input.iter().all(|v| v.is_finite()) {
                    return Err(format!("{file}: non-finite audio"));
                }
                slot.insert(input);
            }
        }
        let mut syllable =
            segment.synthesize(&bank, &cache, rate, preroll).map_err(|err| format!("{} ({}): {err}", segment.note.alias, segment.entry.file))?;
        segment.mix(&mut samples, &mut syllable, rate);
    }
    if !samples.iter().all(|v| v.is_finite()) {
        return Err("Non-finite vocal output".into());
    }
    Ok(Take { samples, preroll })
}
