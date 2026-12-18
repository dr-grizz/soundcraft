//! Map the session clock to acoustic frames once, rounding boundaries rather
//! than durations. A single phoneme sequence spans all connected syllables.
use crate::Result;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct Note {
    start: usize,
    end: usize,
    phones: String,
    nucleus: usize,
    hz: Vec<f32>,
    gain: f32,
    breath: f32,
    formant: f32,
}
#[derive(Deserialize)]
pub struct Score {
    rate: usize,
    transition_ms: usize,
    notes: Vec<Note>,
}

#[derive(Default)]
pub struct Frames {
    pub phones: Vec<String>,
    pub durations: Vec<i64>,
    pub f0: Vec<f32>,
    pub gain: Vec<f32>,
    pub shift: Vec<f32>,
    pub air: Vec<f32>,
    pub offset: usize,
    pub len: usize,
}

impl Frames {
    fn phone(&mut self, name: &str, n: usize) {
        if n > 0 {
            self.phones.push(name.to_owned());
            self.durations.push(n as i64);
        }
    }
    fn silence(&mut self, n: usize, pitch: f32) {
        self.phone("SP", n);
        self.f0.extend(std::iter::repeat_n(pitch, n));
        let len = self.f0.len();
        self.gain.resize(len, 0.);
        self.shift.resize(len, 0.);
        self.air.resize(len, 0.);
    }
    fn syllable(&mut self, note: &Note, n: usize, fps: f64) -> Result<()> {
        let phones: Vec<_> = note.phones.split_whitespace().collect();
        if n < phones.len() || note.nucleus >= phones.len() || note.hz.is_empty() {
            return Err(format!("Not enough room for '{}'", note.phones).into());
        }
        // Reserve half the syllable for the vowel. Stops get shorter slots
        // than fricatives and nasals. A very short note keeps one frame per phone.
        let weights = phones
            .iter()
            .map(|p| match *p {
                "P" | "T" | "K" | "D" | "B" | "G" => 0.050,
                "S" | "SH" | "F" | "TH" | "ZH" | "CH" => 0.082,
                _ => 0.065,
            })
            .collect::<Vec<f64>>();
        let consonants = weights.iter().sum::<f64>() - weights[note.nucleus];
        let budget = (n / 2).max(phones.len() - 1);
        let scale = fps.min(budget as f64 / consonants.max(0.001));
        let mut durations = vec![1; phones.len()];
        let mut remaining = budget - (phones.len() - 1);
        for (i, w) in weights.iter().enumerate() {
            if i != note.nucleus {
                let extra = ((*w * scale).round() as usize).saturating_sub(1).min(remaining);
                durations[i] += extra;
                remaining -= extra;
            }
        }
        durations[note.nucleus] = n - budget + remaining;
        for (phone, d) in phones.iter().zip(durations) {
            self.phone(phone, d);
        }
        for i in 0..n {
            let t = i as f32 * (note.hz.len() - 1) as f32 / n.saturating_sub(1).max(1) as f32;
            let a = t.floor() as usize;
            let b = (a + 1).min(note.hz.len() - 1);
            self.f0.push(note.hz[a] + t.fract() * (note.hz[b] - note.hz[a]));
            self.gain.push(note.gain);
            self.air.push(note.breath);
            self.shift.push(note.formant);
        }
        Ok(())
    }
    pub fn build(s: Score, sr: usize, hop: usize) -> Result<Self> {
        let fps = sr as f64 / hop as f64;
        if !(8000..=384000).contains(&s.rate) || s.notes.is_empty() {
            return Err("Invalid score".into());
        }
        let frame = |i: usize| (i as f64 * fps / s.rate as f64).round() as usize;
        let pad = (0.15 * fps).round() as usize;
        let mut out = Frames { offset: pad * hop, ..Default::default() };
        let mut last = 0;
        let mut joins = Vec::new();
        for (i, note) in s.notes.iter().enumerate() {
            if note.start < last || note.end <= note.start || note.end > s.rate * 30 || note.hz.is_empty() {
                return Err("Use a monophonic phrase up to 30 seconds".into());
            }
            if i > 0 && last == note.start {
                joins.push((out.f0.len(), (frame(last) - frame(s.notes[i - 1].start)) / 3, (frame(note.end) - frame(note.start)) / 3));
            }
            out.silence(frame(note.start) - frame(last) + if i == 0 { pad } else { 0 }, note.hz[0]);
            out.syllable(note, frame(note.end) - frame(note.start), fps)?;
            last = note.end;
        }
        out.len = (last as f64 * sr as f64 / s.rate as f64).round() as usize;
        out.silence(pad + 1, *out.f0.last().ok_or("No voiced frames")?);
        for (mid, left, right) in joins {
            let width = ((s.transition_ms as f64 * fps / 2000.).round() as usize).min(left).min(right);
            let a = mid - width;
            let b = mid + width;
            for i in a..b {
                let t = (i - a) as f32 / (b - a) as f32;
                let t = t * t * (3. - 2. * t);
                out.f0[i] = out.f0[a] * (out.f0[b] / out.f0[a]).powf(t);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn note(start: usize, end: usize) -> Note {
        Note { start, end, hz: vec![220., 230.], phones: "S T EY".into(), nucleus: 2, gain: 0.85, formant: -1., breath: 4. }
    }
    #[test]
    fn rounded_frame_boundaries_preserve_the_whole_phrase() {
        let s = Score { rate: 48000, transition_ms: 45, notes: vec![note(2400, 16001), note(16001, 32003), note(36004, 48000)] };
        let f = Frames::build(s, 44100, 512).unwrap();
        assert_eq!(f.len, 44100);
        assert!(f.durations.iter().all(|d| *d > 0));
        assert_eq!(f.durations.iter().sum::<i64>() as usize, f.f0.len());
        assert_eq!(f.gain.len(), f.f0.len());
        assert!(f.phones.iter().filter(|s| *s == "SP").count() >= 3);
        assert!(f.gain.contains(&0.) && f.gain.contains(&0.85));
    }
    #[test]
    fn a_dense_cluster_cannot_displace_a_later_note() {
        let s = Score { rate: 48000, transition_ms: 0, notes: vec![note(0, 240), note(240, 24000)] };
        assert!(Frames::build(s, 44100, 512).is_err());
    }
}
