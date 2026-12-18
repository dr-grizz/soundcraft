//! Time-domain pitch-synchronous overlap-add (Moulines and Charpentier, 1990).
//! Use a steady voiced region for each syllable. Keep the attack at its original
//! speed, then place grains at the requested pitch independently of note length.
use crate::Note;
use soundcraft_dsp::pitch_detect::yin;
use std::f64::consts::PI;

/// Limit YIN's quadratic work even on high-rate sessions. Average before decimation.
fn estimate_period(vowel: &[f32], rate: u32, layer: Option<crate::Layer>) -> Option<f64> {
    let stride = (rate / 12000).max(1) as usize;
    let width = vowel.len().min(rate as usize / 16);
    let mut estimates = Vec::new();
    // A strong upper harmonic can cross the YIN threshold before the
    // fundamental. Use the recording's register even when transposing it.
    let root = layer.map(|l| kamafeu_model::midi_to_freq(f64::from(l.pitch)) as f32);
    for fraction in 1..=3 {
        let start = (vowel.len() - width) * fraction / 4;
        let frame: Vec<f32> = vowel[start..start + width].chunks_exact(stride).map(|chunk| chunk.iter().sum::<f32>() / stride as f32).collect();
        let sr = rate as f32 / stride as f32;
        let estimate = root.and_then(|hz| yin(&frame, sr, hz * 0.84, hz * 1.16, 0.30)).or_else(|| yin(&frame, sr, 60., 1100., 0.2));
        if let Some(frequency) = estimate {
            estimates.push(f64::from(rate) / f64::from(frequency));
        }
        if width == vowel.len() {
            break;
        }
    }
    estimates.sort_by(f64::total_cmp);
    estimates.get(estimates.len() / 2).copied()
}

#[cfg(test)]
#[test]
fn recorded_pitch_guides_period_detection_when_a_harmonic_dominates() {
    let vowel: Vec<f32> = (0..6000)
        .map(|i| {
            let phase = std::f32::consts::TAU * 220. * i as f32 / 48000.;
            0.1 * phase.sin() + 0.6 * (2. * phase).sin()
        })
        .collect();
    let root = crate::Layer { pitch: 57, velocity: 88 };
    let period = estimate_period(&vowel, 48000, Some(root)).unwrap();
    assert!((48000. / period - 220.).abs() < 2.);
}

/// Anchor the first grain to a peak and follow small changes in period. A single
/// rigid grid would lose phase as a recorded singer drifts away from the median.
fn pitch_marks(vowel: &[f32], period: f64, radius: usize) -> Vec<usize> {
    let mut marks = Vec::new();
    let mut expected = radius as f64 + period * 0.5;
    while expected + radius as f64 + period * 0.5 < vowel.len() as f64 {
        let search = period * if marks.is_empty() { 0.5 } else { 0.22 };
        let left = (expected - search).round() as usize;
        let right = (expected + search).round() as usize;
        let Some(peak) = (left..right).max_by(|&a, &b| vowel[a].total_cmp(&vowel[b])) else { break };
        marks.push(peak);
        expected = peak as f64 + period;
    }
    marks
}

/// Both halves of a join meet at the midpoint in semitones. A cubic ramp
/// flattens at the stable pitch. Short syllables always keep a steady centre.
#[derive(Default, Clone, Copy)]
pub(crate) struct Glide {
    pub incoming: f64,
    pub outgoing: f64,
    pub width: usize,
    /// Extra tail for crossfading. Never stretch the earlier audio to fill it.
    pub extension: usize,
}

impl Glide {
    fn ratio(self, frame: usize, duration: usize) -> f64 {
        let width = self.width.min(duration / 3);
        if width == 0 {
            return 1.0;
        }
        let ease = |distance: usize| {
            let t = 1.0 - (distance as f64 / width as f64).min(1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let semitones = self.incoming * ease(frame) + self.outgoing * ease(duration.saturating_sub(frame));
        (semitones / 12.).exp2()
    }
}

pub(crate) fn sing(
    input: &[f32],
    entry: &crate::Entry,
    rate: u32,
    note: &Note,
    length: usize,
    lead: usize,
    glide: Glide,
) -> Result<Vec<f32>, String> {
    let fixed = crate::frames(entry.fixed, rate);
    let vowel = input.get(fixed..).ok_or("fixed consonant exceeds the sample")?;
    let period = estimate_period(vowel, rate, entry.layer).ok_or("no stable vowel pitch after the fixed consonant")?;
    // Resampling changes the spacing of vowel resonances. Re-space the
    // resulting grains at the score pitch below, leaving the attack untouched.
    let shifted;
    let (vowel, period) = if note.tone.formant != 0. {
        let from = (1000. * (f64::from(note.tone.formant) / 12.).exp2()).round() as u32;
        shifted = soundcraft_dsp::offline::resample(&[vowel.to_vec()], from, 1000).pop().ok_or("could not shift vowel")?;
        (shifted.as_slice(), period * 1000. / f64::from(from))
    } else {
        (vowel, period)
    };
    // Widen the grain for downward transpositions so adjacent windows still meet.
    let hz = kamafeu_model::midi_to_freq(f64::from(note.pitch));
    let radius = period.max(f64::from(rate) / hz * 1.15).ceil() as usize;
    let marks = pitch_marks(vowel, period, radius);
    if marks.is_empty() {
        return Err("voiced region too short for this pitch".into());
    }
    let attack = fixed.min(length);
    if length - attack < radius {
        return Err("note too short for the consonant and one voiced period".into());
    }
    let mut output = vec![0.0_f32; length];
    let mut weights = vec![0.0_f32; length];
    let window: Vec<f32> = (0..2 * radius).map(|i| (0.5 - 0.5 * (PI * i as f64 / radius as f64).cos()) as f32).collect();
    let ms = 1000.0 / f64::from(rate);
    let duration = (note.end - note.start) as f64 * ms;
    let sustain = (length - attack).saturating_sub(glide.extension).max(1);
    let mut center = attack as f64;
    while center < (length + radius) as f64 {
        let dest = center.round() as usize;
        let progress = ((center - attack as f64) / sustain as f64).min(1.0);
        let mark = marks[(progress * (marks.len() - 1) as f64).round() as usize];
        for (i, &weight) in window.iter().enumerate().take((length + radius) - dest).skip(radius.saturating_sub(dest)) {
            let out = dest + i - radius;
            output[out] += vowel[mark + i - radius] * weight;
            weights[out] += weight;
        }
        let pitch = note.hz((center - lead as f64) * ms, duration, progress, sustain as f64 * ms) * glide.ratio(dest.saturating_sub(attack), sustain);
        if !pitch.is_finite() || !(20.0..=6000.0).contains(&pitch) {
            return Err("vibrato outside the supported pitch range".into());
        }
        center += f64::from(rate) / pitch;
    }
    let join = attack.saturating_sub(radius);
    for (i, (sample, weight)) in output.iter_mut().zip(weights).enumerate() {
        *sample /= weight.max(1e-5);
        if i < attack {
            let mix = i.saturating_sub(join) as f32 / (attack - join) as f32;
            *sample = input[i] * (1.0 - mix) + *sample * mix;
        }
    }
    crate::expression::add_breath(&mut output[attack..], rate, note);
    Ok(output)
}
