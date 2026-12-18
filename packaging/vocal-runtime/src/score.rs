//! Map the session clock to acoustic frames once, rounding boundaries rather
//! than durations. A single phoneme sequence spans all connected syllables.
use crate::{Result, timing::Plan};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct Note {
    start: usize,
    end: usize,
    pub phones: String,
    pub nucleus: usize,
    pub pitch: u8,
    pub held: bool,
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
    pub midi: Vec<f32>,
    pub note_dur: Vec<i64>,
    reference: Vec<f32>,
    pub mix: Vec<f32>,
    pub gain: Vec<f32>,
    pub shift: Vec<f32>,
    pub air: Vec<f32>,
    pub offset: usize,
    pub len: usize,
}

impl Frames {
    fn push_midi(&mut self, pitch: u8, n: usize) {
        self.midi.push(f32::from(pitch));
        self.note_dur.push(n as i64);
        self.reference.extend(std::iter::repeat_n(f32::from(pitch), n));
    }
    pub fn inflect(&mut self, predicted: &[f32]) -> Result<()> {
        if predicted.len() != self.f0.len() {
            return Err("Pitch model returned the wrong number of frames".into());
        }
        for (i, hz) in self.f0.iter_mut().enumerate() {
            // Blend the model's departure from the plain MIDI line. The
            // user's own curve and vibrato are already present in hz.
            let delta = ((predicted[i] - self.reference[i]) * 0.55).clamp(-0.55, 0.55);
            *hz *= (delta * self.mix[i] / 12.).exp2();
        }
        Ok(())
    }
    fn silence(&mut self, n: usize, pitch: f32) {
        self.f0.extend(std::iter::repeat_n(pitch, n));
        let len = self.f0.len();
        self.gain.resize(len, 0.);
        self.shift.resize(len, 0.);
        self.air.resize(len, 0.);
    }
    fn expression(&mut self, note: &Note, n: usize) {
        for i in 0..n {
            let t = i as f32 * (note.hz.len() - 1) as f32 / n.saturating_sub(1).max(1) as f32;
            let a = t.floor() as usize;
            let b = (a + 1).min(note.hz.len() - 1);
            self.f0.push(note.hz[a] + t.fract() * (note.hz[b] - note.hz[a]));
            self.gain.push(note.gain);
            self.air.push(note.breath);
            self.shift.push(note.formant);
        }
    }
    pub fn build(s: Score, sr: usize, hop: usize, predict: impl FnOnce(&Plan) -> Result<Option<Vec<f32>>>) -> Result<Self> {
        let fps = sr as f64 / hop as f64;
        if !(8000..=384000).contains(&s.rate) || s.notes.is_empty() {
            return Err("Invalid score".into());
        }
        let frame = |i: usize| (i as f64 * fps / s.rate as f64).round() as usize;
        let pad = (0.15 * fps).round() as usize;
        let mut out = Frames { offset: pad * hop, ..Default::default() };
        let mut plan = Plan::new(fps);
        let mut last = 0;
        let mut joins = Vec::new();
        for (i, note) in s.notes.iter().enumerate() {
            if note.start < last || note.end <= note.start || note.end > s.rate * 30 || note.hz.is_empty() {
                return Err("Use a monophonic phrase up to 30 seconds".into());
            }
            let gap = frame(note.start) - frame(last);
            let n = frame(note.end) - frame(note.start);
            if n == 0 {
                return Err("A note is shorter than one acoustic frame".into());
            }
            if i == 0 || gap > 0 && !connected(&s, &s.notes[i - 1], note) {
                let (len, keep) = if i == 0 { (gap + pad, pad) } else { (gap, gap.div_ceil(2)) };
                plan.rest(len, keep, note.pitch);
                out.push_midi(note.pitch, len);
                out.silence(len, note.hz[0]);
            } else {
                let prior = frame(last) - frame(s.notes[i - 1].start);
                joins.push((out.f0.len(), prior / 3, n / 3));
            }
            let mut length = n;
            if let Some(next) = s.notes.get(i + 1)
                && next.start > note.end
                && connected(&s, note, next)
            {
                length += frame(next.start) - frame(note.end);
            }
            plan.syllable(note, length)?;
            out.push_midi(note.pitch, length);
            out.expression(note, n);
            // Carry the outgoing expression through a short articulation gap.
            // Do not stretch a drawn pitch curve over the extra frames.
            for values in [&mut out.f0, &mut out.gain, &mut out.air, &mut out.shift] {
                values.resize(values.len() + length - n, *values.last().ok_or("Missing note expression")?);
            }
            last = note.end;
        }
        out.len = (last as f64 * sr as f64 / s.rate as f64).round() as usize;
        let pitch = s.notes.last().ok_or("Missing final note")?.pitch;
        plan.rest(pad + 1, pad + 1, pitch);
        out.push_midi(pitch, pad + 1);
        out.silence(pad + 1, *out.f0.last().ok_or("No voiced frames")?);
        out.mix.resize(out.f0.len(), 0.);
        for (mid, left, right) in joins {
            let width = ((s.transition_ms as f64 * fps / 2000.).round() as usize).min(left).min(right);
            let shoulder = ((fps * 0.13).round() as usize).min(5 * width);
            let before = shoulder.min(left);
            let after = shoulder.min(right);
            for (i, mix) in out.mix[mid - before..mid + after].iter_mut().enumerate() {
                let u = before.abs_diff(i) as f32 / if i < before { before } else { after } as f32;
                *mix = 1. - u * u * (3. - 2. * u);
            }
            let a = mid - width;
            let b = mid + width;
            for i in a..b {
                let t = (i - a) as f32 / (b - a) as f32;
                let t = t * t * (3. - 2. * t);
                out.reference[i] = out.reference[a] + (out.reference[b] - out.reference[a]) * t;
                out.f0[i] = out.f0[a] * (out.f0[b] / out.f0[a]).powf(t);
            }
        }
        let prediction = predict(&plan)?;
        plan.apply(&mut out, prediction)?;
        Ok(out)
    }
}

fn connected(s: &Score, a: &Note, b: &Note) -> bool {
    // A written break separates a stop from a following Y. Joining them
    // can turn two words into a single CH or JH sound.
    let separate = matches!(a.phones.split_whitespace().next_back(), Some("T" | "D")) && b.phones.split_whitespace().next() == Some("Y");
    !separate && b.start - a.end <= s.rate * s.transition_ms.min(65) / 1000
}

#[cfg(test)]
mod tests {
    use super::*;
    fn note(start: usize, end: usize) -> Note {
        Note { start, end, pitch: 57, held: false, hz: vec![220., 230.], phones: "S T EY".into(), nucleus: 2, gain: 0.85, formant: -1., breath: 4. }
    }
    fn line(notes: Vec<Note>) -> Score {
        Score { rate: 48000, transition_ms: 50, notes }
    }

    fn render(notes: Vec<Note>) -> Frames {
        let f = Frames::build(line(notes), 48000, 480, |_| Ok(None)).unwrap();
        assert!(f.durations.iter().all(|d| *d > 0));
        assert_eq!(f.durations.iter().sum::<i64>() as usize, f.f0.len());
        assert_eq!(f.note_dur.iter().sum::<i64>() as usize, f.f0.len());
        assert_eq!(f.gain.len(), f.f0.len());
        f
    }

    fn onset(f: &Frames, phone: &str) -> usize {
        let n = f.phones.iter().position(|p| p == phone).unwrap();
        f.durations[..n].iter().sum::<i64>() as usize
    }

    #[test]
    fn consonants_before_a_beat_are_audible_but_never_cut_from_the_first_note() {
        let f = render(vec![note(0, 24000), Note { phones: "TH IH NG".into(), nucleus: 1, ..note(24000, 48000) }]);
        let start = f.offset / 480;
        assert_eq!(onset(&f, "S"), start);
        assert!(onset(&f, "TH") < start + 50);
        assert_eq!(onset(&f, "IH"), start + 50);
        assert!(f.gain[onset(&f, "TH")] > 0.);
        let mut hiss: Vec<_> = (0..f.len).map(|i| if i % 2 == 0 { 1. } else { -1. }).collect();
        crate::diction::shape(&mut hiss, &f, 48000, 480);
        let vowel = (onset(&f, "IH") - start) * 480;
        let th = (onset(&f, "TH") - start) * 480;
        assert!(hiss[th..vowel].iter().map(|x| x.abs()).sum::<f32>() < (vowel - th) as f32 * 0.6);
        assert_eq!(hiss[vowel], 1.);
        let lead = render(vec![note(12000, 24000)]);
        assert!(onset(&lead, "S") >= start && onset(&lead, "S") < start + 25);
        assert!(lead.gain[onset(&lead, "S")] > 0.);
        assert_eq!(onset(&lead, "EY"), start + 25);
    }

    #[test]
    fn duration_weights_move_the_release_without_moving_the_next_vowel() {
        let predict = |weight| {
            Frames::build(line(vec![Note { phones: "AH S".into(), nucleus: 0, ..note(0, 24000) }, note(24000, 48000)]), 48000, 480, |plan| {
                assert_eq!(plan.groups.iter().map(|g| g.count).sum::<usize>(), plan.phones.len());
                assert_eq!(plan.phones.len(), plan.midi.len());
                let mut weights = vec![1.; plan.phones.len()];
                weights[1] = 32.;
                weights[2] = weight;
                Ok(Some(weights))
            })
            .unwrap()
        };
        let a = predict(1.);
        let b = predict(18.);
        assert_eq!(a.phones, ["SP", "AH", "S", "T", "EY", "SP"]);
        assert!(onset(&a, "S") > onset(&b, "S"));
        assert_eq!(onset(&a, "EY"), onset(&b, "EY"));
        assert!(Frames::build(line(vec![note(0, 24000)]), 48000, 480, |_| Ok(Some(vec![1.]))).is_err());
    }

    #[test]
    fn holds_keep_one_vowel_and_pause_separation_survives_a_stop_before_y() {
        let held = render(vec![note(0, 24000), Note { phones: "EY T".into(), nucleus: 0, held: true, ..note(24000, 48000) }]);
        assert_eq!(held.phones, ["SP", "S", "T", "EY", "T", "SP"]);
        let pair = |last: &str| {
            render(vec![
                Note { phones: format!("EH {last}"), nucleus: 0, ..note(0, 24000) },
                Note { phones: "Y UW".into(), nucleus: 1, ..note(25440, 48000) },
            ])
        };
        let linked = pair("N");
        assert_eq!(linked.phones, ["SP", "EH", "N", "Y", "UW", "SP"]);
        assert!(linked.gain[linked.offset / 480 + 51] > 0.);
        let paused = pair("T");
        assert_eq!(paused.phones, ["SP", "EH", "T", "SP", "Y", "UW", "SP"]);
        assert_eq!(paused.gain[paused.offset / 480 + 50], 0.);
    }

    #[test]
    fn pitch_model_only_shapes_the_join_and_respects_zero_glide() {
        let mut f = render(vec![note(0, 24000), note(24000, 48000)]);
        let before = f.f0.clone();
        f.inflect(&vec![70.; before.len()]).unwrap();
        let mid = f.offset / 480 + 50;
        assert!(f.f0[mid] > before[mid] && f.f0[mid] < before[mid] * 1.04);
        assert_eq!(&f.f0[..mid - 20], &before[..mid - 20]);
        assert_eq!(&f.f0[mid + 20..], &before[mid + 20..]);
        assert!(f.inflect(&[57.]).is_err());
        let mut dry = line(vec![note(0, 24000), note(24000, 48000)]);
        dry.transition_ms = 0;
        let f = Frames::build(dry, 48000, 480, |_| Ok(None)).unwrap();
        assert!(!f.mix.iter().any(|x| *x > 0.));
    }

    #[test]
    fn a_long_predicted_th_yields_to_r_without_delaying_the_vowel() {
        for vowel in ["IY", "UW"] {
            let line = line(vec![Note { phones: format!("TH R {vowel}"), nucleus: 2, ..note(12000, 36000) }]);
            let f = Frames::build(line, 48000, 480, |_| Ok(Some(vec![1., 20., 1., 1., 1.]))).unwrap();
            let th = onset(&f, "TH");
            let r = onset(&f, "R");
            let beat = onset(&f, vowel);
            assert_eq!(beat, f.offset / 480 + 25);
            assert!(th < r && r - th < (beat - r) / 2);
            assert_eq!(f.durations.iter().sum::<i64>() as usize, f.f0.len());
        }
    }

    #[test]
    fn connected_words_share_one_dental_and_leave_room_for_r() {
        let pair = |release: &str, attack: &str, nucleus| {
            render(vec![
                Note { phones: format!("IY {release}"), nucleus: 0, ..note(0, 24000) },
                Note { phones: format!("{attack} AX"), nucleus, ..note(24000, 48000) },
            ])
        };
        let shared = pair("DH", "DH", 1);
        let single = pair("", "DH", 1);
        assert_eq!(shared.phones, single.phones);
        assert_eq!(onset(&shared, "AX"), onset(&single, "AX"));
        assert!(onset(&shared, "AX") - onset(&shared, "DH") < 2 * (onset(&single, "AX") - onset(&single, "DH")));
        let cluster = pair("F T", "TH R", 2);
        assert_eq!(onset(&cluster, "AX"), onset(&single, "AX"));
        assert!(onset(&cluster, "AX") - onset(&cluster, "R") > onset(&cluster, "R") - onset(&cluster, "TH"));
    }

    #[test]
    fn a_dense_first_release_keeps_a_frame_for_every_sound() {
        let short = || Note { phones: "S IH K S TH S".into(), nucleus: 1, ..note(0, 2880) };
        let f = render(vec![short(), Note { phones: "EY".into(), nucleus: 0, ..note(2880, 24000) }]);
        assert_eq!(f.phones, ["SP", "S", "IH", "K", "S", "TH", "S", "EY", "SP"]);
        assert_eq!(onset(&f, "EY"), f.offset / 480 + 6);
        // With no spare frames, the second note must pay for its own attack.
        let g = render(vec![short(), note(2880, 24000)]);
        assert_eq!(onset(&g, "EY"), onset(&f, "EY") + 2);
        assert_eq!(g.len, f.len);
    }

    #[test]
    fn rounded_frame_boundaries_preserve_the_whole_phrase() {
        let s = Score { rate: 48000, transition_ms: 45, notes: vec![note(2400, 16001), note(16001, 32003), note(36004, 48000)] };
        let f = Frames::build(s, 44100, 512, |_| Ok(None)).unwrap();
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
        assert!(Frames::build(s, 44100, 512, |_| Ok(None)).is_err());
    }
}
