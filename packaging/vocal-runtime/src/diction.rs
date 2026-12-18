//! Offline articulation after the vocoder, before the singer's gain envelope.
use crate::score::Frames;

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn pole(hz: f32, rate: usize) -> f32 {
    1. - (-std::f32::consts::TAU * hz / rate as f32).exp()
}

// Band-limit a short, repeatable breath at the bank's own sample rate.
fn air(n: usize, rate: usize, mut seed: u32, center: f32) -> Vec<f32> {
    let (high, low) = (pole(center * 0.55, rate), pole(center * 1.65, rate));
    let (mut a, mut b, mut c) = (0., 0., 0.);
    (0..n)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let x = seed as i32 as f32 / 2147483648.;
            a += high * (x - a);
            b += low * (x - a - b);
            c += low * (b - c);
            c
        })
        .collect()
}

fn dental(section: &mut [f32], voiced: bool, rate: usize, seed: u32, level: f32) {
    let n = section.len();
    let noise = air(n, rate, seed, if voiced { 3700. } else { 5000. });
    // Keep the singer's own low harmonics in DH. For TH diffuse the
    // narrow sibilant peak, including at the end of a fading vowel.
    let ratio = rms(section) / level;
    let weak = (1. - ratio / 0.25).clamp(0., 1.);
    let amount = if voiced { 0.044 + weak * 0.025 } else { 0.115 + weak * 0.16 };
    let strength = level * amount / rms(&noise).max(1e-6);
    let alpha = pole(1250., rate);
    let mut low = 0.;
    let fade = (rate as f32 * 0.006).min(n as f32 * 0.3);
    let body = if voiced { (0.49 / ratio.max(0.07)).clamp(1., 6.) - 1. } else { 0. };
    for (i, (x, h)) in section.iter_mut().zip(noise).enumerate() {
        low += alpha * (*x - low);
        let t = i as f32 / n as f32;
        let ramp = (i.min(n - 1 - i) as f32 / fade).min(1.);
        let w = ramp * ramp * (3. - 2. * ramp);
        let swell = (std::f32::consts::PI * t * t).sin();
        let pulse = if voiced { 1. + 0.6 * (low / (level * ratio.max(0.02))).clamp(-1., 1.) } else { 1. };
        let attenuation = if voiced { 0.29 } else { 0.90 };
        *x += w * (attenuation * (low - *x) + body * low + h * strength * pulse * (0.1 + 1.2 * swell));
    }
}

// TH before R has a short dental contact. Fade the high cut across
// the handoff so the vocoder's residual hiss doesn't reappear on the
// first voiced frame. The air itself ends much sooner than the filter.
fn dental_r(section: &mut [f32], contact: usize, rate: usize, seed: u32, level: f32) {
    let tail = section.len() - contact;
    let air_len = contact + tail / 3;
    let noise = air(air_len, rate, seed, 4500.);
    let strength = level * 0.125 / rms(&noise).max(1e-6);
    let alpha = pole(1250., rate);
    let mut low = 0.;
    // Carry some of the singer's midrange into R, especially before a rounded vowel.
    let alpha2 = pole(1800., rate);
    let mut bass = 0.;
    let fade = (rate as f32 * 0.006).min(contact as f32 * 0.3);
    for (i, x) in section.iter_mut().enumerate() {
        low += alpha * (*x - low);
        bass += alpha2 * (low - bass);
        let t = (i as f32 / fade).min(1.);
        let w = t * t * (3. - 2. * t);
        let u = i.saturating_sub(contact - 1) as f32 / tail as f32;
        let hiss = if i < air_len {
            let a = i as f32 / air_len as f32;
            noise[i] * strength * (std::f32::consts::PI * a * a).sin()
        } else {
            0.
        };
        let blend = 1. - u * u * (3. - 2. * u);
        *x += w * (blend * (0.88 * (low - *x) + 0.9 * (low - bass)) + hiss);
    }
}

// A weak stop in a cluster can disappear behind a fricative. Reinforce
// just its release, tapering off when the model already supplies a burst.
fn release(section: &mut [f32], center: f32, rate: usize, seed: u32, level: f32) {
    let start = section.len().saturating_sub(rate / 46);
    let tail = &mut section[start..];
    let mut low = 0.;
    let pole = pole(1450., rate);
    let hf = tail
        .iter()
        .map(|&x| {
            low += pole * (x - low);
            (x - low).powi(2)
        })
        .sum::<f32>();
    let existing = (hf / tail.len() as f32).sqrt();
    let missing = level * 0.21 - existing;
    if missing <= 0. {
        return;
    }
    let n = tail.len();
    let noise = air(n, rate, seed, center);
    let strength = missing / rms(&noise).max(1e-6);
    for (i, (x, h)) in tail.iter_mut().zip(noise).enumerate() {
        let t = i as f32 / (n - 1).max(1) as f32;
        *x += h * strength * 7. * t * (1. - t).powi(2);
    }
}

pub fn shape(samples: &mut [f32], f: &Frames, rate: usize, hop: usize) {
    let mut cursor = 0;
    for (index, (phone, d)) in f.phones.iter().zip(&f.durations).enumerate() {
        let start = cursor;
        cursor += *d as usize * hop;
        let end = cursor.saturating_sub(f.offset).min(samples.len());
        let first = start.saturating_sub(f.offset).min(end);
        let p = phone.as_str();
        if first == end || !matches!(p, "TH" | "DH" | "B" | "P" | "D" | "T" | "G" | "K") {
            continue;
        }
        let neighbor = |i| {
            f.phones.get(i).is_some_and(|s: &String| {
                matches!(s.as_str(), "F" | "S" | "Z" | "TH" | "DH" | "SH" | "W" | "R" | "L" | "N" | "K" | "T" | "P" | "B" | "G" | "D")
            })
        };
        let level = rms(&samples[first.saturating_sub(rate / 3)..(end + rate / 3).min(samples.len())]);
        if level < 1e-6 {
            continue;
        }
        let seed = (first as u32).wrapping_mul(0x71ab_49c5) | 1;
        if p == "TH" && f.phones.get(index + 1).is_some_and(|s| s == "R") {
            let tail = (f.durations[index + 1] as usize * hop / 2).min(rate * 24 / 1000).min(samples.len() - end);
            if tail > 0 {
                dental_r(&mut samples[first..end + tail], end - first, rate, seed, level);
                continue;
            }
        }
        let section = &mut samples[first..end];
        if matches!(p, "TH" | "DH") {
            dental(section, p == "DH", rate, seed, level);
        } else if neighbor(index.saturating_sub(1)) || neighbor(index + 1) {
            let center = match p {
                "P" | "B" => 1550.,
                "T" | "D" => 4900.,
                _ => 2600.,
            };
            release(section, center, rate, seed, level);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phrase(phones: &[&str]) -> Frames {
        let mut f = Frames::default();
        for p in phones {
            f.phones.push(p.to_string());
            f.durations.push(6);
        }
        f
    }

    #[test]
    fn three_softens_the_hiss_into_r_but_free_and_a_detached_r_are_unchanged() {
        for (rate, hop) in [(16000, 128), (44100, 512), (96000, 1024)] {
            let span = 6 * hop;
            let original: Vec<_> = (0..span * 4).map(|i| if i % 2 == 0 { 0.08 } else { -0.08 }).collect();
            let render = |words: &[&str]| {
                let mut samples = original.clone();
                shape(&mut samples, &phrase(words), rate, hop);
                samples
            };
            let three = render(&["TH", "R", "IY", "SP"]);
            let free = render(&["F", "R", "IY", "SP"]);
            assert_eq!(free, original);
            assert!(rms(&three[span..span + hop]) < rms(&free[span..span + hop]));
            assert_eq!(&three[span + span / 2..], &original[span + span / 2..]);
            let separate = render(&["TH", "SP", "R", "UW"]);
            assert_eq!(&separate[span..], &original[span..]);
            let voiced = render(&["DH", "R", "UW", "SP"]);
            assert_eq!(&voiced[span..], &original[span..]);
        }
    }

    #[test]
    fn a_quiet_final_dental_gets_air_without_extending_into_silence() {
        let f = phrase(&["UW", "TH", "SP"]);
        let mut samples = vec![0.; 3 * 2880];
        shape(&mut samples, &f, 48000, 480);
        assert!(samples.iter().all(|x| *x == 0.));
        samples[..2880].fill(0.08);
        let mut repeat = samples.clone();
        for take in [&mut samples, &mut repeat] {
            shape(take, &f, 48000, 480);
            assert!(take[..2880].iter().all(|x| *x == 0.08));
            assert!(rms(&take[2880..5760]) > 0.);
            assert!(take[5759..].iter().all(|x| *x == 0.));
        }
        assert_eq!(samples, repeat);
    }

    #[test]
    fn voiced_dentals_preserve_the_periodic_component_with_less_friction() {
        let voice: Vec<_> = (0..3072).map(|i| (i as f32 * std::f32::consts::TAU / 200.).sin() * 0.12).collect();
        let residual = |phone| {
            let mut samples = voice.clone();
            shape(&mut samples, &phrase(&[phone]), 44100, 512);
            let delta: Vec<_> = samples.iter().zip(&voice).map(|(x, v)| x - v).collect();
            rms(&delta)
        };
        assert!(residual("DH") < residual("TH"));
        assert!(residual("DH") > residual("D"));
        assert_eq!(residual("S"), 0.);
    }

    #[test]
    fn only_a_weak_cluster_release_needs_an_extra_burst() {
        let f = phrase(&["F", "T", "W"]);
        let mut samples = vec![0.08; 3 * 2880];
        samples[2880..5760].fill(0.);
        shape(&mut samples, &f, 48000, 480);
        assert_eq!(rms(&samples[2880..4320]), 0.);
        assert!(rms(&samples[4320..5760]) > 0.);
        let mut noisy: Vec<_> = (0..samples.len()).map(|i| if i % 2 == 0 { 0.1 } else { -0.1 }).collect();
        let original = noisy.clone();
        shape(&mut noisy, &f, 48000, 480);
        assert_eq!(noisy, original);
    }
}
