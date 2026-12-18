//! Isolated offline worker for trusted, locally installed English DiffSinger
//! banks. The host supplies the score and owns all session/file mutations.
mod bank;
mod score;
mod timing;
use bank::Bank;
use ort::{
    session::Session,
    value::{DynValue, Tensor},
};
use score::Frames;
use std::{
    collections::HashMap,
    env,
    io::{Read, Write},
    path::PathBuf,
};
use timing::Plan;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Inputs = HashMap<&'static str, DynValue>;

fn run(model: PathBuf, mut args: Inputs) -> Result<HashMap<String, DynValue>> {
    let mut session = Session::builder()?.with_intra_threads(4)?.commit_from_memory(&std::fs::read(&model)?)?;
    args.retain(|name, _| session.inputs.iter().any(|i| i.name == *name));
    for input in &session.inputs {
        if !args.contains_key(input.name.as_str()) {
            return Err(format!("Unsupported {} input in {}", input.name, model.display()).into());
        }
    }
    Ok(session.run(args)?.into_iter().map(|(name, v)| (name.to_owned(), v)).collect())
}
fn vector(data: Vec<f32>) -> Result<DynValue> {
    Ok(Tensor::from_array(([1, data.len()], data))?.into_dyn())
}
fn scalar(x: i64) -> Result<DynValue> {
    Ok(Tensor::from_array((Vec::<usize>::new(), vec![x]))?.into_dyn())
}
fn tokens(bank: &Bank, phones: &[String]) -> Result<Inputs> {
    let n = phones.len();
    let mut args = Inputs::new();
    let mut tokens = Vec::new();
    let mut langs = Vec::new();
    for p in phones {
        let (token, lang) = bank.phone(p).ok_or_else(|| format!("Missing English phoneme {p}"))?;
        tokens.push(token);
        langs.push(lang);
    }
    args.insert("tokens", Tensor::from_array(([1, n], tokens))?.into_dyn());
    args.insert("languages", Tensor::from_array(([1, n], langs))?.into_dyn());
    Ok(args)
}

fn speaker(bank: &Bank, args: &mut Inputs, len: usize) -> Result<()> {
    if !bank.speaker.is_empty() {
        args.insert("spk_embed", Tensor::from_array(([1, len, bank.speaker.len()], bank.speaker.repeat(len)))?.into_dyn());
    }
    Ok(())
}

fn predict_duration(bank: &Bank, plan: &Plan) -> Result<Option<Vec<f32>>> {
    let Some(model) = bank.duration()? else { return Ok(None) };
    let mut encoder = tokens(&model, &plan.phones)?;
    let n = plan.groups.len();
    let counts = plan.groups.iter().map(|g| g.count as i64).collect::<Vec<_>>();
    let lengths = plan.groups.iter().map(|g| g.frames as i64).collect::<Vec<_>>();
    encoder.insert("word_div", Tensor::from_array(([1, n], counts))?.into_dyn());
    encoder.insert("word_dur", Tensor::from_array(([1, n], lengths))?.into_dyn());
    let mut encoded = run(model.model(model.config.linguistic.as_deref())?, encoder)?;
    let mut args = Inputs::new();
    for name in ["encoder_out", "x_masks"] {
        if let Some(value) = encoded.remove(name) {
            args.insert(name, value);
        }
    }
    let n = plan.phones.len();
    args.insert("ph_midi", Tensor::from_array(([1, n], plan.midi.clone()))?.into_dyn());
    speaker(&model, &mut args, n)?;
    let out = run(model.model(model.config.dur.as_deref())?, args)?;
    Ok(Some(values(&out, "ph_dur_pred")?))
}

fn base(bank: &Bank, frames: &Frames, steps: i64) -> Result<Inputs> {
    let n = frames.phones.len();
    let mut args = tokens(bank, &frames.phones)?;
    for key in ["durations", "ph_dur"] {
        args.insert(key, Tensor::from_array(([1, n], frames.durations.clone()))?.into_dyn());
    }
    speaker(bank, &mut args, frames.f0.len())?;
    args.insert("steps", scalar(steps)?);
    Ok(args)
}
fn values(out: &HashMap<String, DynValue>, key: &str) -> Result<Vec<f32>> {
    let (_, samples) = out.get(key).ok_or_else(|| format!("Missing output {key}"))?.try_extract_tensor::<f32>()?;
    if samples.is_empty() || !samples.iter().all(|v| v.is_finite()) {
        return Err(format!("Invalid output {key}").into());
    }
    Ok(samples.to_vec())
}
fn inflections(bank: &Bank, f: &mut Frames) -> Result<()> {
    if !f.mix.iter().any(|x| *x > 0.) {
        return Ok(());
    }
    let Some(p) = bank.pitch()? else { return Ok(()) };
    let mut encoded = run(p.model(p.config.linguistic.as_deref())?, base(&p, f, 10)?)?;
    let mut args = base(&p, f, 10)?;
    let frames = f.f0.len();
    args.insert("encoder_out", encoded.remove("encoder_out").ok_or("Missing pitch encoder")?);
    args.insert("note_midi", vector(f.midi.clone())?);
    args.insert("note_dur", Tensor::from_array(([1, f.note_dur.len()], f.note_dur.clone()))?.into_dyn());
    args.insert("pitch", vector(vec![0.; frames])?);
    args.insert("expr", vector(vec![1.; frames])?);
    args.insert("retake", Tensor::from_array(([1, frames], vec![true; frames]))?.into_dyn());
    let prediction = run(p.model(p.config.pitch.as_deref())?, args)?;
    f.inflect(&values(&prediction, "pitch_pred")?)
}

fn variance(bank: &Bank, frames: &Frames) -> Result<(Vec<f32>, Vec<f32>)> {
    let len = frames.f0.len();
    let Some(v) = bank.variance()? else { return Ok((vec![-50.; len], vec![0.; len])) };
    let mut encoded = run(v.model(v.config.linguistic.as_deref())?, base(&v, frames, 40)?)?;
    let mut args = base(&v, frames, 40)?;
    args.insert("encoder_out", encoded.remove("encoder_out").ok_or("Missing variance encoder")?);
    args.insert("pitch", vector(frames.f0.iter().map(|f| 69. + 12. * (f / 440.).log2()).collect())?);
    let mut count = 0;
    for (name, key) in
        [("energy", "predict_energy"), ("breathiness", "predict_breathiness"), ("voicing", "predict_voicing"), ("tension", "predict_tension")]
    {
        if v.config.prediction.get(key).and_then(serde_json::Value::as_bool) == Some(true) {
            count += 1;
            args.insert(name, vector(vec![0.; len])?);
        }
    }
    if count == 0 {
        return Err("No supported variance channels".into());
    }
    args.insert("retake", Tensor::from_array(([1, len, count], vec![true; len * count]))?.into_dyn());
    let out = run(v.model(v.config.variance.as_deref())?, args)?;
    let get = |name, default| if out.contains_key(name) { values(&out, name) } else { Ok(vec![default; len]) };
    Ok((get("breathiness_pred", -50.)?, get("tension_pred", 0.)?))
}
fn synthesize(bank: &Bank, f: &Frames) -> Result<Vec<f32>> {
    let (mut air, mut tension) = variance(bank, f)?;
    let len = f.f0.len();
    if air.len() != len || tension.len() != len {
        return Err("Unaligned expression channels".into());
    }
    for i in 0..len {
        air[i] = (air[i] + f.air[i] * 0.20).min(0.);
        tension[i] += 0.4 * (f.gain[i] - 0.9);
    }
    let mut args = base(bank, f, 20)?;
    args.insert("f0", vector(f.f0.clone())?);
    args.insert("tension", vector(tension)?);
    args.insert("breathiness", vector(air)?);
    args.insert("gender", vector(f.shift.clone())?);
    args.insert("velocity", vector(vec![1.; len])?);
    let depth = bank.config.max_depth.unwrap_or(1.).clamp(0.01, 1.);
    args.insert("depth", Tensor::from_array((Vec::<usize>::new(), vec![depth]))?.into_dyn());
    let mut acoustic = run(bank.model(bank.config.acoustic.as_deref())?, args)?;
    let mut voc = Inputs::new();
    voc.insert("mel", acoustic.remove("mel").ok_or("Missing acoustic output")?);
    voc.insert("f0", vector(f.f0.clone())?);
    let raw = values(&run(bank.vocoder()?, voc)?, "waveform")?;
    let mut samples = raw.get(f.offset..f.offset + f.len).ok_or("Short vocal output")?.to_vec();
    let hop = bank.config.hop_size;
    // Smooth the note gain across boundaries, including sounding rests.
    let mut gain = 0.;
    let alpha = 1. - (-1.0 / (0.010 * bank.config.sample_rate as f32)).exp();
    // Keep the soft air of unvoiced TH distinct from the sharper S.
    // Crossfade a gentle high cut on just those frames, with no filter reset.
    let low_pass = 1. - (-std::f32::consts::TAU * 2550. / bank.config.sample_rate as f32).exp();
    let (mut dental, mut low) = (0., 0.);
    for (i, x) in samples.iter_mut().enumerate() {
        let frame = (i + f.offset) / hop;
        gain += alpha * (f.gain[frame] - gain);
        dental += alpha * (f.dental[frame] - dental);
        low += low_pass * (*x - low);
        *x = gain * (*x + dental * (low - *x));
    }
    Ok(samples)
}
fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let path = PathBuf::from(args.next().ok_or("Expected dsconfig.yaml")?);
    let bank = Bank::open(&path)?;
    bank.model(bank.config.acoustic.as_deref())?;
    bank.vocoder()?;
    if args.next().is_some_and(|s| s == "--inspect") {
        let companions = [bank.duration()?, bank.pitch()?, bank.variance()?];
        let mut names = Vec::new();
        for key in bank.phones.keys() {
            if !key.contains('/') || key.starts_with("en/") {
                let name = key.trim_start_matches("en/").to_ascii_uppercase();
                if bank.phone(&name).is_some() && companions.iter().flatten().all(|other| other.phone(&name).is_some()) {
                    names.push(name);
                }
            }
        }
        if !names.iter().any(|s| s == "SP") || !names.iter().any(|s| s == "AA") {
            return Err("Expected English ARPAbet and SP in the singer dictionary".into());
        }
        serde_json::to_writer(std::io::stdout(), &names)?;
        return Ok(());
    }
    let library = env::current_exe()?.parent().and_then(|p| p.parent()).ok_or("Missing runtime root")?.join("Frameworks").join(format!(
        "{}onnxruntime{}",
        env::consts::DLL_PREFIX,
        env::consts::DLL_SUFFIX
    ));
    ort::init_from(library.canonicalize()?.to_str().ok_or("Invalid runtime path")?).commit()?;
    let score = serde_json::from_reader(std::io::stdin().take(4 << 20))?;
    let mut frames = Frames::build(score, bank.config.sample_rate, bank.config.hop_size, |plan| predict_duration(&bank, plan))?;
    inflections(&bank, &mut frames)?;
    let samples = synthesize(&bank, &frames)?;
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    out.write_all(&(bank.config.sample_rate as u32).to_le_bytes())?;
    for sample in samples {
        out.write_all(&sample.to_le_bytes())?
    }
    out.flush()?;
    Ok(())
}
