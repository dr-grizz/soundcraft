//! A group runs from one vowel (or rest) to the next vowel. Its consonants
//! include the current syllable's release and the following syllable's attack.
//! The singer predicts their proportions. The score owns the boundaries.
use crate::{
    Result,
    score::{Frames, Note},
};

pub struct Group {
    pub count: usize,
    pub frames: usize,
    // Minimum silence to retain before an attack, including the worker pad.
    silence: Option<usize>,
}

pub struct Plan {
    pub phones: Vec<String>,
    pub midi: Vec<i64>,
    pub groups: Vec<Group>,
    fps: f64,
}

fn typical_ms(phone: &str) -> f64 {
    match phone {
        "S" | "SH" | "F" | "ZH" => 92.,
        "TH" => 76.,
        "TR" | "DR" => 110.,
        "JH" | "CH" | "Z" | "NG" => 90.,
        "P" | "T" | "K" => 69.,
        "B" | "D" | "G" => 43.,
        "Y" | "W" | "R" | "DH" => 62.,
        _ => 80.,
    }
}

fn emphasis(phone: &str) -> f32 {
    match phone {
        "DH" => 1.1,
        "D" | "B" | "G" | "DR" => 1.55,
        "T" | "P" | "K" | "TR" | "F" | "V" => 1.3,
        "S" | "SH" | "Z" | "ZH" | "CH" | "JH" | "HH" => 1.09,
        _ => 1.,
    }
}

impl Plan {
    pub fn new(fps: f64) -> Self {
        Self { phones: Vec::new(), midi: Vec::new(), groups: Vec::new(), fps }
    }

    pub fn rest(&mut self, frames: usize, protected: usize, pitch: u8) {
        self.phones.push("SP".into());
        self.midi.push(pitch.into());
        self.groups.push(Group { count: 1, frames, silence: Some(protected) });
    }

    pub fn syllable(&mut self, note: &Note, frames: usize) -> Result<()> {
        let sounds: Vec<_> = note.phones.split_whitespace().collect();
        if frames < sounds.len() || note.nucleus >= sounds.len() {
            return Err(format!("Not enough room for '{}'", note.phones).into());
        }
        let (attack, body) = sounds.split_at(note.nucleus);
        let prev = self.groups.last_mut().ok_or("Missing initial rest")?;
        if note.held && prev.silence.is_none() && attack.is_empty() && self.phones[self.phones.len() - prev.count] == body[0] {
            // One sustained vowel, even as the pitch changes over several notes.
            self.phones.extend(body[1..].iter().map(|s| s.to_string()));
            self.midi.extend(std::iter::repeat_n(i64::from(note.pitch), body.len() - 1));
            prev.count += body.len() - 1;
            prev.frames += frames;
            return Ok(());
        }
        // A clip can start exactly on the first note. Give its attack time
        // inside the note rather than synthesizing it into discarded padding.
        let advance = if let Some(min) = prev.silence {
            let wanted = (attack.iter().map(|p| typical_ms(p)).sum::<f64>() * self.fps / 1000.).round() as usize;
            wanted.max(attack.len()).saturating_sub(prev.frames - min).min((frames / 3).max(attack.len()))
        } else {
            attack.len().saturating_sub(prev.frames - prev.count)
        };
        let advance = advance.min(frames - body.len());
        prev.count += attack.len();
        prev.frames += advance;
        self.groups.push(Group { count: body.len(), frames: frames - advance, silence: None });
        self.phones.extend(sounds.iter().map(|p| p.to_string()));
        self.midi.extend(std::iter::repeat_n(i64::from(note.pitch), sounds.len()));
        Ok(())
    }

    pub fn apply(self, out: &mut Frames, prediction: Option<Vec<f32>>) -> Result<()> {
        if let Some(v) = &prediction
            && (v.len() != self.phones.len() || !v.iter().all(|x| x.is_finite()))
        {
            return Err("Duration model returned an invalid phoneme sequence".into());
        }
        let mut at = 0;
        let mut first = 0;
        for group in &self.groups {
            let end = at + group.frames;
            let next = first + group.count;
            let sounds = &self.phones[first..next];
            let predicted = prediction.as_ref().map(|p| &p[first..next]);
            let lengths = group.lengths(sounds, predicted, self.fps);
            if group.silence.is_some() && group.count > 1 {
                // Use the following note's expression for a pickup in a rest.
                for values in [&mut out.gain, &mut out.shift, &mut out.air] {
                    let level = values[end];
                    values[at + lengths[0]..end].fill(level);
                }
            }
            for (i, (phone, d)) in sounds.iter().zip(lengths).enumerate() {
                if i > 0 {
                    let factor = emphasis(phone);
                    for v in &mut out.gain[at..at + d] {
                        *v *= factor;
                    }
                }
                // One contact when a word ends and the next begins with the
                // same consonant. Repeated vowels still articulate separately.
                if i > 0
                    && out.phones.last() == Some(phone)
                    && let Some(last) = out.durations.last_mut()
                {
                    *last += d as i64;
                } else {
                    out.phones.push(phone.clone());
                    out.durations.push(d as i64);
                }
                at += d;
            }
            first = next;
        }
        Ok(())
    }
}

impl Group {
    fn lengths(&self, phones: &[String], weights: Option<&[f32]>, fps: f64) -> Vec<usize> {
        if self.count == 1 {
            return vec![self.frames];
        }
        let total = weights.map_or(0., |w| w.iter().map(|x| x.max(0.) as f64).sum::<f64>());
        let mut extra = Vec::new();
        for (i, p) in phones.iter().enumerate().skip(1) {
            let nominal = fps * typical_ms(p) / 1000.;
            let target = if let Some(w) = weights
                && total > 0.
            {
                let learned = self.frames as f64 * w[i].max(0.) as f64 / total;
                // Limit outliers on long vowels and give soft releases a floor.
                0.75 * learned.clamp(nominal * 0.6, nominal * 1.55) + 0.25 * nominal
            } else {
                nominal
            };
            // A hiss or doubled contact can consume most of a short group.
            // Reserve more of the available time for the stop or glide.
            let adjacent = |phone: &str| phone == p || matches!((p.as_str(), phone), ("TH", "DH") | ("DH", "TH"));
            let touching = i > 1 && adjacent(&phones[i - 1]) || phones.get(i + 1).is_some_and(|next| adjacent(next));
            let target = if touching {
                target * 0.65
            } else if p == "R" && phones[i - 1] == "TH" {
                // Let the liquid emerge after the brief dental contact.
                target.max(nominal * 1.45)
            } else if p == "TH" && phones.get(i + 1).is_some_and(|next| next == "R") {
                target.min(nominal * 0.79)
            } else if self.count > 2 && self.silence.is_none() {
                match p.as_str() {
                    "S" | "SH" | "Z" | "F" | "V" => target.min(nominal * 0.84),
                    "B" | "D" | "G" => target.max(nominal * 1.35),
                    "T" | "K" | "P" | "R" | "L" | "W" | "TH" => target.clamp(nominal, nominal * 1.15),
                    _ => target,
                }
            } else {
                target
            };
            extra.push((target - 1.).max(0.));
        }
        // Give every consonant at least one frame. Round cumulative weights
        // so a dense cluster cannot push the next syllable off the beat.
        let minimum = self.silence.unwrap_or_else(|| (self.frames * 2 / 5).max(1));
        let room = (self.frames - (self.count - 1)).saturating_sub(minimum);
        let scale = (room as f64 / extra.iter().sum::<f64>().max(1.)).min(1.);
        let mut result = vec![self.frames];
        let mut sum = 0.;
        for x in extra {
            let next = sum + x * scale;
            let n = 1 + next.round() as usize - sum.round() as usize;
            result[0] -= n;
            result.push(n);
            sum = next;
        }
        // In "three" and "through", keep the combined pickup but let the
        // R start voicing early. Transfer whole frames only after rounding
        // so the preceding release and the vowel beat stay in place.
        let contact = ((fps * 0.044).round() as usize).max(1);
        for (i, pair) in phones.windows(2).enumerate().skip(1) {
            if pair == ["TH", "R"] {
                let transfer = result[i].saturating_sub(contact);
                result[i] -= transfer;
                result[i + 1] += transfer;
            }
        }
        result
    }
}
