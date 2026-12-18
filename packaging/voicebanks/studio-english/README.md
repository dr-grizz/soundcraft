# Preparing Studio English

This optional offline tool makes a SoundCraft singing voicebank from the English recordings in [wik_wav’s singing corpus](https://huggingface.co/datasets/wik-wav/lem-singing-corpus). It uses the human training split from revision `b0abb62885d662d718af017afff75cea94f4fff8`. It checks SHA-256 for both input files and the license and source fields on each English take. The separate synthetic extension is excluded.

The recordings and annotations are [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Keep [Credits.txt](Credits.txt), the original LICENSE and the sample provenance with the bank. Retain credit, links and a description of changes when sharing adaptations. The source character and identity are outside this adaptation.

## Build

From the checkout root, run these commands with Python 3.11 and about 7 GB of free space. The fresh work directory holds the input files, virtual environment and result. Preparation extracts temporary audio and removes it on completion. SoundCraft itself runs the native Rust synthesizer offline and needs only the finished bank.

```sh
builder="$PWD/packaging/voicebanks/studio-english/build.py"
work="$(mktemp -d)"
cd "$work" || exit 1
python3.11 -m venv venv
venv/bin/python -m pip install numpy==1.26.4 scipy==1.16.3 pyarrow==21.0.0
source_url=https://huggingface.co/datasets/wik-wav/lem-singing-corpus/resolve/b0abb62885d662d718af017afff75cea94f4fff8
curl -fL "$source_url/utau/train-00000-of-00001.parquet" -o corpus.parquet
curl -fL "$source_url/LICENSE" -o LICENSE
venv/bin/python "$builder"
open .  # macOS
```

Copy the entire `Studio English` folder to a permanent location. Open [Lyrics…](../../../docs/vocal-rendering.md) and choose its `oto.ini`. To package it with the macOS app, place the folder at `Contents/Resources/Voicebanks/Studio English` **before signing**. The **Use Studio English** shortcut appears when that file is present. A standard Cargo build omits the recordings.

## How the recordings are selected

- The input contains 7,153 English takes by one performer. Recordings cover MIDI pitches 45, 49, 52, 54, 57, 61, 64, 66 and 69. The source labels describe larynx positions.
- The builder measures periodicity, tuning, drift, level and brightness across three windows of each vowel. It filters unstable or short sounds and ranks the rest by level and spectral balance within each alias and pitch. It favors stable, distinct performances near three target levels. The resulting soft, medium and strong layers represent estimated effort. Some sounds vary more in color than loudness.
- Groups without three eligible sustained samples are omitted. The renderer selects the nearest available group for that sound. Each of the 15 vowels has all 27 combinations. Consonants and endings stay at their original speed and have one sample per available pitch.
- Expect 2,989 groups of three voiced samples plus 3,361 short consonants and endings, totaling 12,328 mono 48 kHz PCM16 WAV files. Each row in `Sources.tsv` identifies an original take, its half-open frame range at 44.1 kHz, measured features and applied gain. The output also includes short edge fades, timing entries and resampling. The gain ceiling leaves headroom at joins.
