//! Index the unmodified dictionary at build time. No runtime file or network access.
use flate2::read::GzDecoder;
use std::io::{self, Read};
use std::{env, fs, path::PathBuf};

fn main() -> io::Result<()> {
    let path = "data/cmudict.dict.gz";
    println!("cargo:rerun-if-changed={path}");
    let mut raw = String::new();
    GzDecoder::new(fs::File::open(path)?).read_to_string(&mut raw)?;
    let mut entries = raw
        .lines()
        .filter_map(|line| {
            let clean = line.split_once('#').map_or(line, |(head, _)| head).trim();
            let (word, phones) = clean.split_once(' ')?;
            // The unsuffixed pronunciation is the default. Other readings can be entered by hand.
            (!word.ends_with(')')).then_some((word, phones))
        })
        .collect::<Vec<_>>();
    entries.sort_unstable();
    let mut index = Vec::with_capacity(entries.len() * 4);
    let mut lexicon = String::new();
    for (word, phones) in entries {
        index.extend_from_slice(&u32::try_from(lexicon.len()).map_err(io::Error::other)?.to_le_bytes());
        lexicon.push_str(word);
        lexicon.push(' ');
        lexicon.push_str(phones);
        lexicon.push('\n');
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("missing build directory"))?);
    fs::write(out.join("pronunciations.txt"), lexicon)?;
    fs::write(out.join("offsets.bin"), index)
}
