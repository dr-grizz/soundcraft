//! Offline US English pronunciations. Phone names and stress follow CMUdict
//! (https://www.speech.cs.cmu.edu/cgi-bin/cmudict). Split by vowel nuclei,
//! assigning the longest legal English onset to the following syllable.
use crate::MAX_NOTES;

const LEXICON: &str = include_str!(concat!(env!("OUT_DIR"), "/pronunciations.txt"));
const INDEX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/offsets.bin"));
const CONSONANTS: &str = "B CH D DH F G HH JH K L M N NG P R S SH T TH V W Y Z ZH";
const VOWELS: &str = "AA AE AH AO AW AY EH ER EY IH IY OW OY UH UW";
const CLUSTERS: &[&str] = &[
    "B L", "B R", "D R", "D W", "F L", "F R", "G L", "G R", "K L", "K R", "K W", "P L", "P R", "S K", "S L", "S M", "S N", "S P", "S T", "S W",
    "SH R", "T R", "T W", "TH R", "TH W", "S K L", "S K R", "S K W", "S P L", "S P R", "S T R",
];

#[derive(Debug, Clone, PartialEq)]
pub struct Syllable {
    pub word: String,
    pub part: usize,
    pub count: usize,
    pub onset: Vec<String>,
    pub vowel: String,
    /// CMUdict stress for automatic readings. Bracketed phones are literal.
    pub stress: Option<u8>,
    pub coda: Vec<String>,
    pub held: bool,
}

impl Syllable {
    pub fn phones(&self) -> String {
        self.onset.iter().chain([&self.vowel]).chain(&self.coda).cloned().collect::<Vec<_>>().join(" ")
    }

    pub fn label(&self) -> String {
        if self.count == 1 { self.word.clone() } else { format!("{} {}/{}", self.word, self.part, self.count) }
    }
}

fn lookup(word: &str) -> Option<&'static str> {
    let (mut left, mut right) = (0, INDEX.len() / 4);
    while left < right {
        let mid = left + (right - left) / 2;
        let start = u32::from_le_bytes(INDEX.get(mid * 4..mid * 4 + 4)?.try_into().ok()?) as usize;
        let (key, phones) = LEXICON.get(start..)?.split_once('\n')?.0.split_once(' ')?;
        match key.cmp(word) {
            std::cmp::Ordering::Less => left = mid + 1,
            std::cmp::Ordering::Greater => right = mid,
            std::cmp::Ordering::Equal => return Some(phones),
        }
    }
    None
}

fn vowel(phone: &str) -> bool {
    VOWELS.split_whitespace().any(|p| p == phone)
}

fn onset_len(cluster: &[&str]) -> usize {
    for n in (2..=cluster.len().min(3)).rev() {
        let tail = &cluster[cluster.len() - n..];
        if (n == 2 && tail[1] == "Y") || CLUSTERS.contains(&tail.join(" ").as_str()) {
            return n;
        }
    }
    usize::from(!cluster.is_empty() && cluster.last() != Some(&"NG"))
}

fn split_word(word: &str, reading: &str, automatic: bool, out: &mut Vec<Syllable>) -> Result<(), String> {
    let raw: Vec<_> = reading.split_whitespace().collect();
    let phones: Vec<_> = raw.iter().map(|p| p.trim_end_matches(['0', '1', '2'])).collect();
    let mut nuclei = Vec::new();
    for (i, &p) in phones.iter().enumerate() {
        if vowel(p) {
            nuclei.push(i);
        } else if !CONSONANTS.split_whitespace().any(|c| c == p) {
            return Err(format!("Unknown English phone '{p}' in {word}"));
        }
    }
    if nuclei.is_empty() || phones.len() > 64 {
        return Err(format!("Use a pronunciation with a vowel and at most 64 sounds for '{word}'"));
    }
    let owned = |span: &[&str]| span.iter().map(|s| (*s).to_owned()).collect();
    let mut start = 0;
    for (index, &peak) in nuclei.iter().enumerate() {
        let end = nuclei.get(index + 1).map_or(phones.len(), |&next| next - onset_len(&phones[peak + 1..next]));
        out.push(Syllable {
            word: word.into(),
            part: index + 1,
            count: nuclei.len(),
            onset: owned(&phones[start..peak]),
            vowel: phones[peak].into(),
            stress: if automatic { raw[peak][phones[peak].len()..].parse().ok() } else { None },
            coda: owned(&phones[peak + 1..end]),
            held: false,
        });
        start = end;
    }
    Ok(())
}

/// A plus sign holds the previous vowel over another note. The closing sounds
/// move to the final note of the hold. Brackets supply a custom ARPAbet reading.
pub fn pronounce(lyrics: &str) -> Result<Vec<Syllable>, String> {
    if lyrics.len() > 32_768 {
        return Err("Lyrics exceed 32 KiB".into());
    }
    let mut out: Vec<Syllable> = Vec::new();
    let normalized = lyrics.replace(['’', '‘'], "'");
    let mut rest = normalized.as_str();
    while !rest.is_empty() {
        if let Some(tail) = rest.strip_prefix('+') {
            let prev = out.last_mut().ok_or("A hold (+) needs a preceding syllable")?;
            let held = Syllable {
                word: "+".into(),
                part: 1,
                count: 1,
                onset: Vec::new(),
                vowel: prev.vowel.clone(),
                stress: prev.stress,
                coda: std::mem::take(&mut prev.coda),
                held: true,
            };
            out.push(held);
            rest = tail;
        } else if let Some(tail) = rest.strip_prefix('[') {
            let (custom, after) = tail.split_once(']').ok_or("Close the bracket after the English sounds")?;
            if custom.len() > 240 {
                return Err("Shorten the bracketed pronunciation".into());
            }
            split_word(custom, &custom.to_ascii_uppercase(), false, &mut out)?;
            rest = after;
        } else {
            let word_end = rest.find(|c: char| !(c.is_alphanumeric() || c == '\'')).unwrap_or(rest.len());
            if word_end == 0 {
                let Some(c) = rest.chars().next() else { break };
                if c == ']' {
                    return Err("Unexpected closing bracket in lyrics".into());
                }
                rest = &rest[c.len_utf8()..];
                continue;
            }
            let word = &rest[..word_end];
            rest = &rest[word_end..];
            if word.len() > 128 {
                return Err("Word too long in lyrics".into());
            }
            let lower = word.to_lowercase();
            let phones = lookup(&lower)
                .or_else(|| lookup(lower.trim_matches('\'')))
                .ok_or_else(|| format!("Unknown word '{word}'. Replace it with sounds in brackets, such as [HH AH L OW]."))?;
            split_word(word, phones, true, &mut out)?;
        }
        if out.len() > MAX_NOTES {
            return Err(format!("Use at most {MAX_NOTES} syllables"));
        }
    }
    if out.is_empty() {
        return Err("Enter English lyrics".into());
    }
    Ok(out)
}
