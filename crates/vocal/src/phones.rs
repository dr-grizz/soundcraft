//! Resolve a syllable once for both the editor preview and the renderer.
//! English aliases use CMU phone names. Simple consonant-vowel banks
//! approximate the vowel inventory and supply short recorded consonants.
use super::{Syllable, Voicebank as Bank};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Piece {
    pub alias: String,
    pub attack_only: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Articulation {
    pub alias: String,
    pub approximate: bool,
    pub(crate) before: Vec<Piece>,
    pub(crate) after: Vec<Piece>,
}

impl Articulation {
    pub fn samples(&self) -> Vec<&str> {
        self.before.iter().map(|p| p.alias.as_str()).chain([self.alias.as_str()]).chain(self.after.iter().map(|p| p.alias.as_str())).collect()
    }
}

fn consonant(p: &str) -> String {
    match p {
        "TH" => "f".into(),
        "DH" => "d".into(),
        "HH" => "h".into(),
        "JH" | "ZH" => "j".into(),
        "NG" => "n".into(),
        _ => p.to_ascii_lowercase(),
    }
}

fn vowel(p: &str) -> (&'static str, Option<&'static str>) {
    match p {
        "AO" | "OW" => ("o", None),
        "EH" => ("e", None),
        "ER" => ("e", Some("r")),
        "IY" | "IH" => ("i", None),
        "UH" | "UW" => ("u", None),
        "AW" => ("a", Some("u")),
        "AY" => ("a", Some("i")),
        "OY" => ("o", Some("i")),
        "EY" => ("e", Some("i")),
        _ => ("a", None),
    }
}

fn find(bank: &Bank, phones: &str) -> Option<String> {
    [phones.to_string(), phones.to_ascii_lowercase()].into_iter().find(|s| bank.contains_key(s))
}

fn consonant_sample(bank: &Bank, phone: &str, context: &str, approx: &mut bool) -> Result<Piece, String> {
    if let Some(alias) = find(bank, context).or_else(|| find(bank, phone)) {
        return Ok(Piece { alias, attack_only: false });
    }
    *approx = true;
    let c = consonant(phone);
    if bank.contains_key(&c) {
        return Ok(Piece { alias: c, attack_only: false });
    }
    for v in ["a", "e", "i", "o", "u"] {
        let alias = format!("{c}{v}");
        if bank.has_attack(&alias) {
            return Ok(Piece { alias, attack_only: true });
        }
    }
    Err(format!("no consonant for {phone} (tried '{context}' and '{c}')"))
}

// An explicit override names the entire sample. Never reinterpret a custom name.
fn resolve(bank: &Bank, s: &Syllable, manual: &str) -> Result<Articulation, String> {
    let exact = |alias| Articulation { alias, ..Articulation::default() };
    if !manual.is_empty() {
        if !bank.contains_key(manual) {
            return Err(format!("missing alias '{manual}'"));
        }
        return Ok(exact(manual.into()));
    }
    // A two-phone vowel-consonant recording is a release, not a sustainable
    // vowel. Use the nucleus first, then splice the release below.
    if (s.coda.is_empty() || !s.onset.is_empty())
        && let Some(alias) = find(bank, &s.phones())
    {
        return Ok(exact(alias));
    }
    let last = s.onset.last().map_or("-", String::as_str);
    let cv = format!("{last} {}", s.vowel);
    let (v, offglide) = vowel(&s.vowel);
    let roman = if last == "-" { v.to_string() } else { format!("{}{v}", consonant(last)) };
    let (alias, prefix, approximate) = if let Some(alias) = find(bank, &cv) {
        (alias, s.onset.len().saturating_sub(1), false)
    } else if bank.contains_key(&roman) {
        (roman, s.onset.len().saturating_sub(1), true)
    } else if let Some(alias) = find(bank, &s.vowel) {
        (alias, s.onset.len(), false)
    } else if bank.contains_key(v) {
        (v.to_string(), s.onset.len(), true)
    } else {
        return Err(format!("missing '{cv}' or '{roman}'"));
    };
    let mut art = Articulation { alias, approximate, ..Articulation::default() };
    for (i, c) in s.onset[..prefix].iter().enumerate() {
        let prev = if i == 0 { "-" } else { &s.onset[i - 1] };
        art.before.push(consonant_sample(bank, c, &format!("{prev} {c}"), &mut art.approximate)?);
    }
    if approximate
        && let Some(tail) = offglide
        && bank.contains_key(tail)
    {
        art.after.push(Piece { alias: tail.into(), attack_only: false });
    }
    let mut prev = &s.vowel;
    for c in &s.coda {
        art.after.push(consonant_sample(bank, c, &format!("{prev} {c}"), &mut art.approximate)?);
        prev = c;
    }
    Ok(art)
}

/// Missing samples are reported per note so a singer can be corrected in one pass.
pub fn resolve_english(oto: &[u8], syllables: &[Syllable], overrides: &[String]) -> Result<Vec<Result<Articulation, String>>, String> {
    Bank::parse(oto)?.resolve_english(syllables, overrides)
}

impl Bank {
    pub fn resolve_english(&self, syllables: &[Syllable], overrides: &[String]) -> Result<Vec<Result<Articulation, String>>, String> {
        if syllables.len() > crate::MAX_NOTES || (!overrides.is_empty() && overrides.len() != syllables.len()) {
            return Err("Expected one override slot per syllable".into());
        }
        Ok(syllables.iter().enumerate().map(|(i, s)| resolve(self, s, overrides.get(i).map_or("", String::as_str))).collect())
    }
}
