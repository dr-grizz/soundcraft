//! The automatable controls are shared by the editor and the offline renderer.
//! Time within a vowel is normalized so changing the tempo preserves the shape.
use crate::{MAX_NOTES, Note};
use serde::{Deserialize, Serialize};
use soundcraft_dsp::biquad::{Biquad, FilterType};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Expression {
    /// Offset the sung melody in semitones without editing the MIDI clip.
    #[serde(skip_serializing_if = "unison")]
    pub register: i8,
    pub tone: Tone,
    /// One-based position among visible MIDI notes, like the pronunciation table.
    pub notes: BTreeMap<usize, NoteExpression>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tone {
    /// Shift the vowel resonances in semitones, independently of the sung pitch.
    pub formant: f32,
    pub breathiness: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NoteExpression {
    pub pitch_cents: [i16; 9],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tone: Option<Tone>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vibrato: Option<NoteVibrato>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteVibrato {
    pub depth_cents: u8,
    pub rate_hz: f32,
    pub start_pct: u8,
}

impl NoteVibrato {
    pub fn offset_at(self, fraction: f64, duration_ms: f64) -> f64 {
        kamafeu_model::VibratoParam {
            length_pct: 100. - f64::from(self.start_pct),
            period_ms: 1000. / f64::from(self.rate_hz),
            depth_cents: f64::from(self.depth_cents),
            ..Default::default()
        }
        .pitch_offset_cents_at(fraction * duration_ms, duration_ms)
    }
}

impl Tone {
    fn validate(self) -> Result<(), &'static str> {
        if !(-4.0..=4.0).contains(&self.formant) || self.breathiness > 100 {
            return Err("Use a formant shift of −4 to +4 semitones and breathiness of 0–100%");
        }
        Ok(())
    }
}

fn unison(register: &i8) -> bool {
    *register == 0
}

impl Expression {
    pub fn sung_pitch(&self, midi: u8) -> Result<u8, &'static str> {
        midi.checked_add_signed(self.register)
            .filter(|p| (24..=108).contains(p))
            .ok_or("Choose a vocal register that keeps all sung notes within MIDI 24–108")
    }

    pub fn validate(&self, count: usize) -> Result<(), &'static str> {
        if !(-12..=12).contains(&self.register) {
            return Err("Use a vocal register of −12 to +12 semitones");
        }
        self.tone.validate()?;
        for (&number, note) in &self.notes {
            if number == 0 || number > count.min(MAX_NOTES) {
                return Err("Expression refers to a missing note. Use note numbers starting at 1.");
            }
            if let Some(tone) = note.tone {
                tone.validate()?;
            }
            if note.pitch_cents.iter().any(|c| !(-200..=200).contains(c)) {
                return Err("Each pitch point must be within 200 cents of the sung note");
            }
            if let Some(v) = note.vibrato
                && (v.depth_cents > 100 || !(2.0..=10.0).contains(&v.rate_hz) || v.start_pct > 95)
            {
                return Err("Use vibrato depth of 0–100 cents, rate of 2–10 Hz and start of 0–95%");
            }
        }
        Ok(())
    }

    pub fn apply(&self, notes: &mut [Note]) -> Result<(), &'static str> {
        self.validate(notes.len())?;
        // Check the whole line before changing any of the render notes.
        for note in notes.iter() {
            self.sung_pitch(note.pitch)?;
        }
        for (i, note) in notes.iter_mut().enumerate() {
            note.pitch = self.sung_pitch(note.pitch)?;
            let edit = self.notes.get(&(i + 1)).copied().unwrap_or_default();
            note.tone = edit.tone.unwrap_or(self.tone);
            note.expression = edit;
        }
        Ok(())
    }
}

impl NoteExpression {
    /// Cubic Hermite interpolation with a harmonic mean slope. Flatten extrema
    /// so the curve passes through each point without overshooting the handles.
    pub fn pitch_at(&self, fraction: f64) -> f64 {
        let x = fraction.clamp(0., 1.) * 8.;
        let i = (x as usize).min(7);
        let t = x - i as f64;
        let y = |k: usize| f64::from(self.pitch_cents[k]);
        let slope = |k: usize| {
            if k == 0 {
                return y(1) - y(0);
            }
            if k == 8 {
                return y(8) - y(7);
            }
            let a = y(k) - y(k - 1);
            let b = y(k + 1) - y(k);
            if a * b > 0. { 2. * a * b / (a + b) } else { 0. }
        };
        let d = y(i + 1) - y(i);
        y(i) + t * t * (3. - 2. * t) * d + t * (1. - t) * ((1. - t) * slope(i) - t * slope(i + 1))
    }
}

/// Band-limit aspiration noise and follow the local vowel energy. A per-note
/// seed keeps repeated bounces identical, even if rendered on another worker.
pub(super) fn add_breath(samples: &mut [f32], rate: u32, note: &Note) {
    if note.tone.breathiness == 0 {
        return;
    }
    let sr = rate as f32;
    let mut state = 0x9e37_79b9_u32.wrapping_add(note.start as u32) | 1;
    let filter = |kind, hz| Biquad::design(kind, hz, std::f32::consts::FRAC_1_SQRT_2, 0., sr);
    let mut high = filter(FilterType::HighPass, 1100.);
    let mut low = filter(FilterType::LowPass, (sr * 0.44).min(7600.));
    let follow = 1. - (-1. / (0.008 * sr)).exp();
    let amount = f32::from(note.tone.breathiness) / 100.;
    let gain = 0.68 * amount * (sr / 48000.).sqrt();
    let mut power = 0.;
    for x in samples {
        power += follow * (*x * *x - power);
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        let air = low.process_sample(high.process_sample(state as i32 as f32 / 2147483648.));
        *x = *x * (1. - 0.18 * amount) + air * gain * power.sqrt();
    }
}
