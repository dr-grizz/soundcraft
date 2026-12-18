//! Load English OpenVPI acoustic banks with a local vocoder. Model paths
//! are relative to their own configuration and confined to the singer folder.
use crate::Result;
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
pub struct Config {
    pub acoustic: Option<String>,
    pub linguistic: Option<String>,
    pub variance: Option<String>,
    pub dur: Option<String>,
    pub pitch: Option<String>,
    #[serde(default)]
    use_note_rest: bool,
    #[serde(default)]
    predict_dur: bool,
    pub vocoder: Option<String>,
    pub phonemes: String,
    pub languages: Option<String>,
    pub sample_rate: usize,
    pub hop_size: usize,
    pub hidden_size: Option<usize>,
    pub max_depth: Option<f32>,
    #[serde(default)]
    speakers: Vec<String>,
    #[serde(default)]
    use_lang_id: bool,
    #[serde(flatten)]
    pub prediction: BTreeMap<String, serde_json::Value>,
}
#[derive(Deserialize)]
struct Vocoder {
    model: String,
    sample_rate: usize,
    hop_size: usize,
}
pub struct Bank {
    pub config: Config,
    pub phones: BTreeMap<String, i64>,
    pub language: i64,
    pub speaker: Vec<f32>,
    root: PathBuf,
    dir: PathBuf,
}

fn child(root: &Path, dir: &Path, relative: &str, limit: u64) -> Result<PathBuf> {
    let path = dir.join(relative).canonicalize().map_err(|e| format!("Missing singer resource {relative} ({e})"))?;
    if !path.starts_with(root) || !path.is_file() || path.metadata()?.len() > limit {
        return Err(format!("Invalid singer resource {relative}").into());
    }
    Ok(path)
}
impl Bank {
    pub fn open(path: &Path) -> Result<Self> {
        let path = path.canonicalize()?;
        let root = path.parent().ok_or("Missing singer folder")?;
        Self::load(root, root)
    }
    fn load(root: &Path, dir: &Path) -> Result<Self> {
        let read = |name: &str| -> Result<_> { Ok(fs::read(child(root, dir, name, 4 << 20)?)?) };
        let config: Config = yaml_serde::from_slice(&read("dsconfig.yaml")?)?;
        if !(16000..=96000).contains(&config.sample_rate) || !(128..=2048).contains(&config.hop_size) {
            return Err("Unsupported singer frame rate".into());
        }
        let raw = read(&config.phonemes)?;
        let phones: BTreeMap<String, i64> = if config.phonemes.ends_with(".json") {
            serde_json::from_slice(&raw)?
        } else {
            std::str::from_utf8(&raw)?.split_whitespace().enumerate().map(|(i, k)| (k.to_owned(), (i + 1) as i64)).collect()
        };
        let language = if config.use_lang_id {
            let langs: BTreeMap<String, i64> = serde_json::from_slice(&read(config.languages.as_deref().ok_or("Missing languages file")?)?)?;
            *langs.get("en").ok_or("Singer does not support English")?
        } else {
            0
        };
        let mut speaker = Vec::new();
        if let Some(first) = config.speakers.first() {
            let bytes = read(&format!("{first}.emb"))?;
            if bytes.len() % 4 != 0 || bytes.len() > 4 * 4096 || bytes.is_empty() || config.hidden_size.is_some_and(|n| n != bytes.len() / 4) {
                return Err("Invalid speaker embedding".into());
            }
            speaker.extend(bytes.as_chunks::<4>().0.iter().copied().map(f32::from_le_bytes));
        }
        Ok(Self { config, phones, language, speaker, root: root.into(), dir: dir.into() })
    }
    pub fn phone(&self, name: &str) -> Option<(i64, i64)> {
        let lower = name.to_ascii_lowercase();
        if let Some(id) = self.phones.get(&format!("en/{lower}")) {
            return Some((*id, self.language));
        }
        self.phones.get(&lower).or_else(|| self.phones.get(name)).map(|id| (*id, 0))
    }
    pub fn model(&self, name: Option<&str>) -> Result<PathBuf> {
        child(&self.root, &self.dir, name.ok_or("Missing ONNX model")?, 1 << 30)
    }
    pub fn variance(&self) -> Result<Option<Self>> {
        self.companion("dsvariance")
    }
    pub fn duration(&self) -> Result<Option<Self>> {
        Ok(self.companion("dsdur")?.filter(|b| b.config.predict_dur && b.config.dur.is_some() && b.config.linguistic.is_some()))
    }
    pub fn pitch(&self) -> Result<Option<Self>> {
        Ok(self.companion("dspitch")?.filter(|b| !b.config.use_note_rest && b.config.pitch.is_some() && b.config.linguistic.is_some()))
    }
    fn companion(&self, folder: &str) -> Result<Option<Self>> {
        let dir = self.root.join(folder);
        if !dir.join("dsconfig.yaml").is_file() {
            return Ok(None);
        }
        let bank = Self::load(&self.root, &dir)?;
        if bank.config.hop_size != self.config.hop_size || bank.config.sample_rate != self.config.sample_rate {
            return Err(format!("{folder} must use the same frame rate as the singer").into());
        }
        Ok(Some(bank))
    }
    pub fn vocoder(&self) -> Result<PathBuf> {
        let dir = self.dir.join(self.config.vocoder.as_deref().unwrap_or("dsvocoder"));
        let config: Vocoder = yaml_serde::from_slice(&fs::read(child(&self.root, &dir, "vocoder.yaml", 1 << 20)?)?)?;
        if config.hop_size != self.config.hop_size || config.sample_rate != self.config.sample_rate {
            return Err("Vocoder and singer frame rates differ".into());
        }
        child(&self.root, &dir, &config.model, 1 << 30)
    }
}
