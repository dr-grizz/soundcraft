# Desktop singing runtime

The desktop app and CLI resolve the score in Rust. A separate process renders a phrase, then SoundCraft validates its duration, sample rate and levels before adding the track. Playback uses the saved audio. The sample bank renderer works without these optional components. See [Rendering a vocal](../../docs/vocal-rendering.md) for setup in the editor.

## Build and locate the workers

From this directory, run the following commands.

```sh
cargo test --locked
cargo clippy --locked --all-targets
cargo build --locked --release
```

The independent workspace keeps the dynamically loaded ONNX Runtime dependency out of the main application and browser builds. The tested Apple Silicon package has this layout, relative to the app's `Contents` directory.

```text
MacOS/SoundCraft
MacOS/soundcraft-cli
MacOS/soundcraft-diffsinger
MacOS/audiocpp_cli
Frameworks/libonnxruntime.dylib
Resources/Models/SoulX-Singer-GGUF/soulx-singer-q8_0.gguf
Resources/Models/SoulX-Singer-SVC-GGUF/soulx-singer-svc-q8_0.gguf
Resources/Licenses/
```

For development, set `SOUNDCRAFT_VOCAL_RUNTIME` to the absolute path of a directory with the layout above. The Rust worker locates its own library relative to its executable. Use a regular copy of the worker in `MacOS`. Set `SOUNDCRAFT_VOICE_LIBRARY` to an absolute directory to isolate test registrations and profiles. These environment variables are local setup choices. A MIDI score cannot specify an executable or library. No Python interpreter, server, API token or network connection is needed for rendering.

## DiffSinger

Copy `target/release/soundcraft-diffsinger` into `MacOS`. The worker uses [ort](https://github.com/pykeio/ort) 2.0.0-rc.10 with dynamic loading. The tested native library is `onnxruntime/capi/libonnxruntime.1.32.0.dylib` from the Apple Silicon [ONNX Runtime 1.32.0 wheel](https://pypi.org/project/onnxruntime/1.32.0/). Copy it to `Frameworks/libonnxruntime.dylib` and copy `LICENSE` and `ThirdPartyNotices.txt` to `Resources/Licenses/ONNXRuntime`. Include the licenses of the dependencies pinned in the worker lockfile.

Use a trusted, unpacked English ONNX bank. Test configuration and phoneme coverage with the following command.

```sh
MacOS/soundcraft-diffsinger /absolute/path/to/dsconfig.yaml --inspect
```

This checks inventory and required paths. A render tests the actual tensor signatures. The Rust worker reads score JSON from standard input and emits a little-endian u32 sample rate followed by mono little-endian f32 values. It supports the acoustic model, optional duration, pitch and variance models and a local vocoder. Each asset resolves inside the bank directory. Model files run with the user's permissions. Only install banks from sources you trust.

[CHiAKi 1.8.1](https://huggingface.co/chiakic/chiaki-diffsinger/tree/507f6be1e8275c59522da86e8727a561b207a5e9) was used for local testing. Register the original bank separately. Respect the [creator's terms and credit instructions](https://chiaki.ch/en/character/chiaki). No singer or test recording is included here.

### Phrase timing

A compatible `dsdur` model receives groups from one vowel to the next, with the next onset at the end of the previous group. This puts consonants ahead of the beat. Each group keeps a fixed frame count. Predicted durations are normalized, bounded and rounded cumulatively to give each phone time. If duration prediction is absent, the worker uses English timing rules. `--inspect` checks phonemes across the active model inventories before the host selects additional English symbols.

The host sends transposed note numbers and frequency curves together. The worker shortens repeated consonant contacts and limits the length of hissing sounds in consonant clusters. Adjacent identical consonants share a single articulation.

For adjacent `TH R` sounds, the worker transfers any TH frames beyond about 44 ms to R after rounding durations. This preserves the start of the consonant pair and the following vowel. The air from TH fades early in R. The high-frequency cut fades out over at most 24 ms or half of R, whichever is shorter. This treatment skips `F R`, `DH R` and pairs separated by a pause.

After the vocoder, the worker uses the same phoneme boundaries to soften the upper frequencies of TH and mix in filtered air. DH retains the singer’s low harmonics, which modulate a quieter layer of air. Weak stop releases in clusters receive a short burst only when their high-frequency energy is low. The levels follow the surrounding audio and the note gain envelope. The noise seed depends on the sample position. Neural inference can still vary between takes.

The optional `dspitch` path supports note-duration models without a separate rest tensor. The worker blends a bounded deviation from the underlying MIDI pitch only around glides. Drawn pitch and vibrato remain in the input contour. The voicebank's `dsvariance` path follows that contour. The tested CHiAKi configuration uses 10 pitch, 40 variance and 20 acoustic inference steps.

## SoulX-Singer

The tested build uses the command-line program from the [audio.cpp v0.9.8-mr3-acemusic macOS arm64 Metal archive](https://github.com/0xShug0/audio.cpp/releases/download/v0.9.8-mr3-acemusic/audio-v0.9.8-mr3-acemusic-bin-macos-arm64-metal.tar.gz). Copy `audiocpp_cli` into `MacOS` and keep the license under `Resources/Licenses`. Use the two Q8_0 packages from [audio-cpp/SoulX-Singer-GGUF](https://huggingface.co/audio-cpp/SoulX-Singer-GGUF/tree/ded36295f789661e590e4bf6ad49a25470cf830d). Keep each model's directory name, license files, notices and model card. Direct singing uses the first model. Guide conversion uses the SVC model. The original research project is [SoulX-Singer](https://github.com/Soul-AILab/SoulX-Singer).

| Download | SHA-256 |
|---|---|
| audio.cpp archive | `b0c976526a46b52b37547b6f21ea81f7af2b467ab7f3a560b7dbc792521c61e7` |
| soulx-singer-q8_0.gguf | `c146c09427f88202db37a71869cdd498e6c0e92fa2cd08065bd5c2f735eb82fd` |
| soulx-singer-svc-q8_0.gguf | `1ed47055d338ddaadd7951fd8e19057fb9c367725c91e21b1b3761515db39bbb` |

Before signing an app bundle, sign the helper executables and dynamic library. Verify the bundle, then run its CLI without runtime overrides. Check `vocal.library`, render a phrase with each installed engine and reopen the saved session to confirm playback.
