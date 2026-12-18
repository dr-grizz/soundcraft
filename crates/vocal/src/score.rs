use kamafeu_formats::UstFormat;
use kamafeu_model::{VibratoParam, midi_to_freq};

use crate::bank;

/// A monophonic event, in frames relative to the score origin. Each alias selects
/// one recorded syllable. Pitch and duration are independent of the WAV's speed.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub alias: String,
    pub pitch: u8,
    pub start: usize,
    pub end: usize,
    pub gain: f64,
    /// Original MIDI velocity or UST intensity, independent of output gain.
    pub velocity: u8,
    pub articulation: Option<crate::Articulation>,
    pub(crate) tone: crate::Tone,
    pub(crate) expression: crate::NoteExpression,
    pub(crate) vibrato: VibratoParam,
    pub(crate) lead: Option<f64>,
    pub(crate) overlap: Option<f64>,
}

impl Note {
    pub fn new(alias: String, pitch: u8, start: usize, end: usize) -> Self {
        Self {
            alias,
            pitch,
            start,
            end,
            gain: 1.0,
            velocity: 100,
            articulation: None,
            tone: crate::Tone::default(),
            expression: crate::NoteExpression::default(),
            vibrato: VibratoParam::default(),
            lead: None,
            overlap: None,
        }
    }

    /// Ease into vibrato after the vowel settles. A short passing note stays straight.
    pub fn set_singing_vibrato(&mut self, rate: u32, depth: u32) {
        let ms = self.end.saturating_sub(self.start) as f64 * 1000.0 / f64::from(rate.max(1));
        self.vibrato.length_pct = if ms > 320.0 { (100.0 * (1.0 - 210.0 / ms)).min(72.0) } else { 0.0 };
        self.vibrato.fade_in_pct = 40.0;
        self.vibrato.fade_out_pct = 22.0;
        self.vibrato.depth_cents = f64::from(depth.min(60)) * ((ms - 320.0) / 240.0).clamp(0.0, 1.0);
    }

    /// Frequency at a normalized position in a scored syllable, including the
    /// same manual curve and vibrato used by the sample renderer.
    pub fn sung_hz(&self, position: f64, rate: u32) -> f64 {
        let duration = self.end.saturating_sub(self.start) as f64 * 1000. / rate.max(1) as f64;
        let t = position.clamp(0., 1.);
        self.hz(t * duration, duration, t, duration)
    }

    pub(crate) fn hz(&self, ms: f64, duration: f64, progress: f64, sustain_ms: f64) -> f64 {
        // The custom curve and vibrato span the voiced portion only, even on
        // syllables with long consonants. Keep score and automatic timing intact.
        let modulation = match self.expression.vibrato {
            Some(v) => v.offset_at(progress, sustain_ms),
            None => self.vibrato.pitch_offset_cents_at(ms, duration),
        };
        let cents = self.expression.pitch_at(progress) + modulation;
        midi_to_freq(f64::from(self.pitch) + cents / 100.0)
    }
}

pub const MAX_NOTES: usize = 4096;

#[derive(Default)]
struct EventFields<'a> {
    lyric: &'a str,
    length: bool,
    pitch: bool,
}

impl EventFields<'_> {
    fn check(&self, section: &str) -> Result<(), String> {
        if self.lyric.is_empty() || !self.length || (!self.pitch && !self.lyric.eq_ignore_ascii_case("r")) {
            return Err(format!("UST {section} needs Lyric and Length, plus NoteNum for sung notes"));
        }
        Ok(())
    }
}

/// Kamafeu accepts missing or malformed numbers with defaults. Reject bad score
/// timing and pitches here so that an invalid take never sounds like a valid one.
fn validate_fields(text: &str) -> Result<(), String> {
    let mut events = 0;
    let mut section = None;
    let mut fields = EventFields::default();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.starts_with("[#") && line.ends_with(']') {
            if let Some(name) = section.take() {
                fields.check(name)?;
            }
            if !matches!(line, "[#VERSION]" | "[#SETTING]" | "[#TRACKEND]") {
                events += 1;
                if events > MAX_NOTES {
                    return Err(format!("At most {MAX_NOTES} score events per render"));
                }
                section = Some(line);
                fields = EventFields::default();
            }
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let value = value.trim();
        match key.trim() {
            "Lyric" => fields.lyric = value,
            "Length" => fields.length = true,
            "NoteNum" => fields.pitch = true,
            _ => {}
        }
        let valid = match key.trim() {
            "Tempo" => value.replace(',', ".").parse::<f64>().is_ok_and(|v| v.is_finite() && v > 0.0),
            "NoteNum" => value.parse::<u8>().is_ok_and(|v| v <= 127),
            "Length" => value.parse::<f64>().is_ok_and(|v| v.is_finite() && v > 0.0),
            "Intensity" => value.parse::<f64>().is_ok_and(|v| (0.0..=200.0).contains(&v)),
            _ => true,
        };
        if !valid {
            return Err(format!("UST line {}: invalid {key}", i + 1));
        }
    }
    if let Some(name) = section {
        fields.check(name)?;
    }
    Ok(())
}

pub fn read_ust(bytes: &[u8], rate: u32) -> Result<Vec<Note>, String> {
    let text = bank::text(bytes)?;
    validate_fields(&text)?;
    let project = UstFormat::parse_str(&text).map_err(|err| err.to_string())?;
    let part = project.parts.first().ok_or("The UST has no sung notes")?;
    let frames = |ms: f64| (ms * f64::from(rate) / 1000.0).round() as usize;
    let mut notes = Vec::with_capacity(part.notes.len());
    for input in part.notes.iter() {
        let start = frames(input.position_ms);
        let end = frames(input.position_ms + input.duration_ms);
        let mut note = Note::new(input.lyric.clone(), input.midi_key(), start, end);
        note.gain = input.expressions.volume / 100.0;
        note.velocity = input.expressions.volume.round().clamp(0., 127.) as u8;
        note.lead = input.expressions.preutter_override_ms;
        note.overlap = input.expressions.overlap_override_ms;
        note.vibrato = input.vibrato.clone();
        note.vibrato.normalize();
        notes.push(note);
    }
    Ok(notes)
}
