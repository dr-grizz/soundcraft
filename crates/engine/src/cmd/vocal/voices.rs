//! Per-user singer registrations and private, local reference recordings.
//! No executable or library location is accepted from a score or command.
use super::{CommandSpec, Engine, EngineError, ID, Lyrics, Note, Result, Syllable, Value, always, bad, clip_id, cmd, io, json, neural};
use io::voice_files::local;
use std::{
    env,
    path::{Path, PathBuf},
};
const PROFILE: &str = "vocal.profile";
const INSTALL: &str = "vocal.install";

// Validation is shared with rendering. Report the operation the user chose.
pub(super) fn operation(id: &str, error: EngineError) -> EngineError {
    match error {
        EngineError::BadParams(_, message) => bad(id, message),
        other => other,
    }
}

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(query "vocal.library","List Local Singers",[],None,"{}. List registered DiffSinger banks and local singing profiles.",always,|e,p| library(e,p).map_err(|err| operation("vocal.library",err))),
        // Library changes are independent of session undo. Keep private input paths out of the journal.
        cmd!(@spec false, false, false;
            "vocal.install",
            "Register Singer",
            [],
            None,
            "{name,path}. Register a trusted English DiffSinger dsconfig.yaml in place. Keep its folder intact.",
            always,
            |e,p| install(e,p).map_err(|err| operation(INSTALL,err))
        ),
        cmd!(@spec false, false, false;
            "vocal.profile",
            "Create Singing Profile",
            [],
            None,
            "{name,path,clip?}. Copy 3–20 seconds of isolated singing into a new local profile. Optional matching MIDI clip with saved lyrics enables direct synthesis.",
            always,
            |e,p| profile(e,p).map_err(|err| operation(PROFILE,err))
        ),
    ]
}

pub(super) fn err(e: impl std::fmt::Display) -> EngineError {
    EngineError::Io(e.to_string())
}

pub(super) fn runtime() -> Result<PathBuf> {
    if let Some(root) = env::var_os("SOUNDCRAFT_VOCAL_RUNTIME").map(PathBuf::from).filter(|p| p.is_absolute()) {
        return Ok(root);
    }
    env::current_exe().map_err(err)?.parent().and_then(|p| p.parent()).map(Path::to_owned).ok_or_else(|| bad(ID, "Missing vocal runtime"))
}

fn folder() -> Result<PathBuf> {
    local()?;
    if let Some(root) = env::var_os("SOUNDCRAFT_VOICE_LIBRARY").map(PathBuf::from).filter(|p| p.is_absolute()) {
        return Ok(root);
    }
    let base = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")).map(PathBuf::from).ok_or_else(|| bad(ID, "No personal folder"))?;
    let settings = if cfg!(target_os = "macos") { "Library/Application Support/SoundCraft Vocals" } else { ".soundcraft-vocals" };
    Ok(base.join(settings).join("Voices"))
}
fn name(s: &str) -> Result<String> {
    if s.is_empty() || s.chars().count() > 64 || s.trim() != s || !s.chars().all(|c| c.is_alphanumeric() || " _-".contains(c)) {
        return Err(bad(ID, "Use 1–64 letters, numbers, spaces, underscores or hyphens for a singer name"));
    }
    Ok(s.to_owned())
}
fn required<'a>(p: &'a Value, k: &str) -> Result<&'a str> {
    p.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).ok_or_else(|| bad(ID, format!("Expected {k}")))
}
#[derive(PartialEq, Default)]
pub(super) struct Choice {
    pub diffsinger: Option<String>,
    pub soulx: Option<String>,
    pub convert: Option<String>,
}

impl Choice {
    pub fn read(p: &Value) -> Result<Self> {
        let opt = |k: &str| p.get(k).map(|_| name(required(p, k)?)).transpose();
        let voice = Self { diffsinger: opt("diffsinger")?, soulx: opt("soulx")?, convert: opt("convert")? };
        if [p.get("oto").is_some_and(Value::is_string), voice.diffsinger.is_some(), voice.soulx.is_some()].into_iter().filter(|v| *v).count() != 1 {
            return Err(bad(ID, "Choose one of oto, diffsinger or soulx"));
        }
        if voice != Self::default() {
            local()?;
        }
        Ok(voice)
    }
    pub fn take_name(&self) -> String {
        if self.convert.is_some() {
            return "Converted Vocal.wav".into();
        }
        if let Some(bank) = &self.diffsinger {
            return format!("Vocal - {bank}.wav");
        }
        if self.soulx.is_some() {
            return "Synthesized Vocal.wav".into();
        }
        "Vocal.wav".into()
    }
    pub fn describe(&self, v: &mut Value) {
        if let Some(bank) = &self.diffsinger {
            v["diffsinger"] = json!(bank);
        }
        if let Some(singer) = &self.soulx {
            v["soulx"] = json!(singer);
        }
        if let Some(profile) = &self.convert {
            v["convert"] = json!(profile);
        }
    }
}

fn entries(path: &Path, marker: &str) -> Result<Vec<String>> {
    let mut names = io::voice_files::entries(path, marker)?;
    names.retain(|s| name(s).is_ok());
    Ok(names)
}

fn library(_: &mut Engine, _: &Value) -> Result<Value> {
    let base = folder()?;
    let banks = entries(&base.join("Banks"), "path.txt")?;
    let dir = base.join("Personal");
    let profiles = entries(&dir, "reference.wav")?;
    let aligned: Vec<_> = profiles.iter().filter(|s| io::file_found(dir.join(s).join("score.json"))).collect();
    Ok(json!({"diffsinger":banks,"profiles":profiles,"aligned":aligned,"folder":base}))
}

fn create(base: &Path, artist: &str, files: &[(&str, &[u8])]) -> Result<()> {
    io::voice_files::create(base, &name(artist)?, files)
}

fn install(_: &mut Engine, p: &Value) -> Result<Value> {
    let base = folder()?.join("Banks");
    let artist = name(required(p, "name")?)?;
    let path = io::canonical_path(required(p, "path")?)?;
    if path.file_name().is_none_or(|f| f != "dsconfig.yaml") {
        return Err(bad(INSTALL, "Select the singer's top-level dsconfig.yaml"));
    }
    let phones = neural::inspect(&path)?;
    create(&base, &artist, &[("path.txt", path.to_str().ok_or_else(|| bad(INSTALL, "Use a Unicode path"))?.as_bytes())])?;
    Ok(json!({"diffsinger":artist,"sounds":phones.len()}))
}
pub(super) fn bank(artist: &str) -> Result<PathBuf> {
    let path = folder()?.join("Banks").join(name(artist)?).join("path.txt");
    let bytes = io::read_interchange_file(&path, 32768).map_err(|_| bad(ID, format!("Unknown DiffSinger bank {artist}")))?;
    io::canonical_path(String::from_utf8(bytes).map_err(err)?)
}
pub(super) fn reference(artist: &str, aligned: bool) -> Result<PathBuf> {
    let dir = folder()?.join("Personal").join(name(artist)?);
    if !io::file_found(dir.join("reference.wav")) || (aligned && !io::file_found(dir.join("score.json"))) {
        return Err(bad(ID, format!("Missing {}profile {artist}", if aligned { "aligned " } else { "" })));
    }
    Ok(dir)
}
fn profile(e: &mut Engine, p: &Value) -> Result<Value> {
    let base = folder()?.join("Personal");
    let artist = name(required(p, "name")?)?;
    let path = Path::new(required(p, "path")?);
    let samples = neural::recording(path, 24000)?;
    if !(72000..=480000).contains(&samples.len()) {
        return Err(bad(PROFILE, "Choose 3–20 seconds of clean, isolated singing"));
    }
    let samples = neural::level(samples)?;
    // Look for periodic sound in several separate windows. This catches
    // silent, percussive or noisy inputs without trying to identify a person.
    let voiced = samples
        .as_chunks::<2400>()
        .0
        .iter()
        .step_by(2)
        .filter(|window| {
            let frame: Vec<_> = window.iter().step_by(3).copied().collect();
            soundcraft_dsp::pitch_detect::yin(&frame, 8000., 65., 1050., 0.30).is_some()
        })
        .take(3)
        .count();
    if voiced < 3 {
        return Err(bad(PROFILE, "No stable singing pitch found. Try a clearer solo vocal."));
    }
    let duration = samples.len() as f64 / 24000.;
    let wav = neural::wav(samples, 24000)?;
    let mut files = Vec::new();
    let metadata;
    if p.get("clip").is_some() {
        let clip = clip_id(p, PROFILE)?;
        let (mut notes, _) = super::vocal_notes(e.session(), clip)?;
        let line = super::saved_lyrics(e.session(), clip).ok_or_else(|| bad(PROFILE, "Save the matching lyrics first"))?;
        let rate = e.session().sample_rate.hz();
        let seconds = notes.last().map_or(0., |n| n.end as f64 / rate as f64);
        if (seconds - duration).abs() > 0.5 {
            return Err(bad(PROFILE, "Reference length differs from the MIDI line by over half a second"));
        }
        let score = neural::score(&line, &mut notes, rate, &[])?;
        metadata = serde_json::to_vec(&score.soulx()).map_err(err)?;
        files.push(("score.json", metadata.as_slice()));
    }
    files.push(("reference.wav", wav.as_slice()));
    create(&base, &artist, &files)?;
    Ok(json!({"profile":artist,"seconds":duration,"aligned":p.get("clip").is_some()}))
}

pub(super) fn preview(p: &Value, line: &Lyrics, parts: &[Syllable], notes: &[Note], rate: u32, rows: &mut [Value]) -> Result<usize> {
    let choice = Choice::read(p)?;
    if let Some(profile) = choice.convert {
        reference(&profile, false)?;
    }
    if choice.diffsinger.is_none() && choice.soulx.is_none() {
        return Ok(0);
    }
    neural::check_line(line)?;
    let phones = if let Some(artist) = choice.diffsinger {
        Some(neural::inspect(&bank(&artist)?)?)
    } else {
        reference(choice.soulx.as_deref().ok_or_else(|| bad(ID, "Missing singer"))?, true)?;
        None
    };
    let mut missing = 0;
    for (i, (part, row)) in parts.iter().zip(rows).enumerate() {
        let (symbols, _) = neural::diction(part, phones.as_deref().unwrap_or_default(), notes.get(i), rate);
        if let Some(absent) = symbols.split_whitespace().find(|p| phones.as_ref().is_some_and(|set| !set.iter().any(|s| s == p))) {
            row["error"] = json!(format!("Missing {absent}"));
            missing += 1;
        } else {
            row["samples"] = json!([symbols]);
        }
    }
    Ok(missing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_voice_names_cannot_select_paths_or_replace_an_existing_recording() {
        let tmp = tempfile::tempdir().unwrap();
        for input in ["", "  ", "../other", "Voice/clip", r"a\b", "/tmp", ".."] {
            assert!(create(tmp.path(), input, &[("reference.wav", b"data")]).is_err());
        }
        create(tmp.path(), "Sample", &[("reference.wav", b"first")]).unwrap();
        assert!(create(tmp.path(), "Sample", &[("reference.wav", b"second")]).is_err());
        assert_eq!(std::fs::read(tmp.path().join("Sample/reference.wav")).unwrap(), b"first");
        assert_eq!(entries(tmp.path(), "reference.wav").unwrap(), ["Sample"]);
    }

    #[test]
    fn a_render_requires_exactly_one_singer_and_never_bypasses_confinement() {
        assert!(Choice::read(&json!({"convert":"A"})).is_err());
        assert!(Choice::read(&json!({"oto":"other","soulx":"A"})).is_err());
        assert!(Choice::read(&json!({"soulx":"A","diffsinger":"B"})).is_err());
        let roots = crate::file_access::AutomationRoots::none();
        crate::file_access::confine(Some(&roots), || {
            assert!(folder().is_err());
            assert!(io::voice_files::scratch().is_err());
            assert!(entries(Path::new("."), "path.txt").is_err());
            assert!(Choice::read(&json!({"oto":"voice.ini","convert":"A"})).is_err());
            assert!(Choice::read(&json!({"diffsinger":"B"})).is_err());
        });
    }
}
