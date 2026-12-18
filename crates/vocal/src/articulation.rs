//! Keep the original timing and noise of stop releases and fricatives. Sending
//! these through the vowel pitch tracker would turn them into pitched buzzes.
use crate::{Entry, Note, Segment, Voicebank, frames, phones::Piece, synthesis};
use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;

type Samples<'a> = HashMap<&'a str, Vec<f32>>;

impl Entry {
    fn slice<'a>(&self, cache: &'a Samples<'_>, rate: u32) -> Result<&'a [f32], String> {
        let audio = cache.get(self.file.as_str()).ok_or("unloaded sample")?;
        let from = frames(self.offset, rate);
        let cutoff = frames(self.cutoff.abs(), rate);
        let to = if self.cutoff < 0.0 { from.saturating_add(cutoff).min(audio.len()) } else { audio.len().saturating_sub(cutoff) };
        audio.get(from..to).filter(|s| !s.is_empty()).ok_or_else(|| "offset and cutoff leave no audio".into())
    }
}

fn fragments<'a>(pieces: &[Piece], bank: &Voicebank, note: &Note, cache: &'a Samples<'_>, rate: u32, limit: usize) -> Result<Vec<&'a [f32]>, String> {
    pieces
        .iter()
        .map(|p| {
            let entry = bank.select(&p.alias, note).ok_or("missing consonant")?;
            let s = entry.slice(cache, rate)?;
            let mut len = limit.min(s.len());
            if p.attack_only {
                len = len.min(frames(if entry.lead > 0. { entry.lead } else { entry.fixed }, rate));
            }
            if len < frames(5.0, rate) {
                return Err(format!("not enough time for '{}'", p.alias));
            }
            // Diphones end at the consonant. For a consonant borrowed from a CV
            // recording use only its leading attack, never the following vowel.
            Ok(if p.alias.contains(' ') { &s[s.len() - len..] } else { &s[..len] })
        })
        .collect()
}

fn append(out: &mut Vec<f32>, next: &[f32], overlap: usize) {
    let start = out.len() - overlap;
    for (i, (left, right)) in out[start..].iter_mut().zip(next).enumerate() {
        let t = (i + 1) as f32 / (overlap + 1) as f32 * FRAC_PI_2;
        *left = *left * t.cos() + right * t.sin();
    }
    out.extend_from_slice(&next[overlap..]);
}

impl Segment<'_> {
    pub(super) fn synthesize(&self, bank: &Voicebank, cache: &Samples<'_>, rate: u32, preroll: usize) -> Result<Vec<f32>, String> {
        let slice = self.entry.slice(cache, rate)?;
        let fixed = frames(self.entry.fixed, rate);
        let lead = self.note.start + preroll - self.start;
        let length = self.end - self.start;
        let sing = |n, lead| synthesis::sing(slice, self.entry, rate, self.note, n, lead, self.glide);
        let Some(a) = self.note.articulation.as_ref().filter(|a| !a.before.is_empty() || !a.after.is_empty()) else {
            return sing(length, lead);
        };
        let count = a.before.len() + a.after.len();
        let limit = frames(80.0, rate).min(length.saturating_sub(fixed) / (2 * count));
        let before = fragments(&a.before, bank, self.note, cache, rate, limit)?;
        let after = fragments(&a.after, bank, self.note, cache, rate, limit)?;
        let join = before.iter().chain(&after).map(|s| s.len() / 3).min().unwrap_or(0).min(frames(12.0, rate));
        let added = |parts: &[&[f32]]| parts.iter().map(|p| p.len() - join).sum::<usize>();
        let onset = added(&before);
        let body = sing(length - onset - added(&after), lead.saturating_sub(onset))?;
        let mut out = Vec::with_capacity(length);
        for part in before.into_iter().chain([body.as_slice()]).chain(after) {
            let overlap = if out.is_empty() { 0 } else { join };
            append(&mut out, part, overlap);
        }
        Ok(out)
    }
}
