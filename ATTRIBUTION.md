# Attribution

Every asset bundled with or committed to SoundCraft is listed here with its author, source and
license. `cargo xtask assets` fails CI when a tracked asset file has no row.

**Rule:** no Avid, Pro Tools, Adobe or other proprietary icons, images, sounds or presets — ever.
Assets must be original, public domain (CC0) or permissively licensed. See `AGENTS.md`.

## Icons

All UI icons (tools, transport, track buttons) are drawn procedurally in
`crates/ui-egui/src/icons.rs` by the SoundCraft contributors (MIT OR Apache-2.0). No UI icon image
files are used. The app icon (`assets/app-icon/`, a singing nightingale drawn as original SVG by
the SoundCraft contributors) is listed under Files below.

## Audio

The demo session's audio (drums, bass, pad) and its MIDI parts are synthesised in code in
`crates/engine/src/demo.rs` by the SoundCraft contributors (MIT OR Apache-2.0). The demo session uses no bundled samples.

## Singing synthesis

| Component | Source | License |
|---|---|---|
| Desktop voice library and render jobs | [tempfile 3.27.0](https://crates.io/crates/tempfile/3.27.0), tempfile contributors | MIT OR Apache-2.0 |
| [Optional Rust singer worker](packaging/vocal-runtime/) | SoundCraft contributors, including synthetic score tests. [ort](https://github.com/pykeio/ort), [yaml_serde](https://crates.io/crates/yaml_serde), [Serde](https://serde.rs/) and [ONNX Runtime](https://github.com/microsoft/onnxruntime) | MIT OR Apache-2.0 for the worker and direct Rust dependencies. MIT for ONNX Runtime. See the runtime package notices. |
| Optional offline synthesis and conversion | [Soul-AILab, SoulX-Singer](https://github.com/Soul-AILab/SoulX-Singer), [Q8 GGUF packages](https://huggingface.co/audio-cpp/SoulX-Singer-GGUF/tree/ded36295f789661e590e4bf6ad49a25470cf830d), [audio.cpp](https://github.com/0xShug0/audio.cpp) | Apache-2.0 with accompanying Amphion, Whisper and RMVPE notices. Models, executables, personal recordings and registered banks are outside this repository. |
| Optional Studio English voicebank | [wik_wav, singing corpus v1.1.0](https://huggingface.co/datasets/wik-wav/lem-singing-corpus/tree/b0abb62885d662d718af017afff75cea94f4fff8), English recordings and annotations cut, layered, faded, level adjusted and resampled by the [offline builder](packaging/voicebanks/studio-english/README.md) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), see `Studio English/Credits.txt`, `LICENSE` and `Sources.tsv` in the generated bank |
| UST reader, score model, Andromeda envelopes and Galapagos dependency | [Kamafeu Contributors, 4.0.0 workspace](https://github.com/studiopomar/kamafeu/tree/b2d8d11b023ef26bcf22db0e7489bd5716193500), unmodified Rust library dependencies | MIT |
| `crates/vocal/data/cmudict.dict.gz` | [CMU Pronouncing Dictionary, Carnegie Mellon University, 74790861](https://github.com/cmusphinx/cmudict/tree/74790861f652b15e4ac49015a90074ad62a27690), original data compressed with gzip, indexed at build time | BSD-2-Clause, see `crates/vocal/data/LICENSE` |
| Dictionary decompression during build | [flate2 1.1.10, Alex Crichton and contributors](https://crates.io/crates/flate2/1.1.10) | MIT |
| English test phrases, synthetic tones, note sequences and lyric dialog inputs | Original test cases written by SoundCraft contributors in `crates/vocal/src/tests.rs`, `crates/engine/src/cmd/vocal/tests.rs`, `apps/soundcraft-cli/tests/it/behaviour.rs`, `crates/engine/src/cmd/vocal/neural.rs`, `packaging/vocal-runtime/src/score.rs`, `packaging/vocal-runtime/src/diction.rs` and `crates/ui-egui/tests/it/focused_dialog_buttons.rs` | MIT OR Apache-2.0 |
| Shift-JIS text decoding | [encoding_rs 0.8.44](https://crates.io/crates/encoding_rs/0.8.44) | MIT and BSD-3-Clause |
| Score library dependencies | [yaml_serde 0.10.7](https://crates.io/crates/yaml_serde/0.10.7), [libyaml-rs 0.3.0](https://crates.io/crates/libyaml-rs/0.3.0), [midly 0.5.3](https://crates.io/crates/midly/0.5.3), [ryu 1.0.23](https://crates.io/crates/ryu/1.0.23) | MIT, MIT, Unlicense, BSL-1.0 respectively |
| Test scores, timing entries and tones | Written and synthesized in `crates/vocal/src/tests.rs`, `crates/engine/src/cmd/vocal/tests.rs` and `crates/ui-egui/src/import.rs` by the SoundCraft contributors | MIT OR Apache-2.0 |

## Fonts

SoundCraft ships one font file, for the web build only. Everything else is the default fonts
shipped inside the `egui` crate (Ubuntu-Light: Ubuntu Font Licence 1.0; Hack: MIT; Noto Emoji:
OFL-1.1; emoji-icon-font: MIT) and, at runtime, the operating system's own UI fonts when available
(never redistributed).

The browser cannot reach the operating system's fonts, and egui's bundled faces carry no Han
glyphs, so a Simplified Chinese interface would draw boxes. `assets/fonts/NotoSansSC-SoundCraftSubset.ttf`
is therefore compiled into the web build alone (`crates/ui-egui/src/fonts.rs`): a subset of the
Noto Sans SC variable font, pinned at weight 400 and reduced with fontTools to the UI glyph set
(the zh-Hans catalog, GB 2312 level-1 common characters, ASCII, Latin-1 letters and the UI's
punctuation, arrows and triangles; about 1.1 MiB). It is SIL Open Font License 1.1 — see
`assets/fonts/OFL.txt`. Native builds never embed it and keep drawing with system fonts.

## Bundled egui font icons

These dependency fonts are embedded by the pinned egui font definitions; no font file is added
here. The subset uses default_fonts; the parent face uses monochrome_emoji_fonts.

| Asset | Author | Source | Licence |
|---|---|---|---|
| `epaint_default_fonts/fonts/egui-icons.ttf` | John Slegers (emoji-icon-font) | https://github.com/storytold/egui/blob/6d518fc799681571963842f95b55a6b68431b15a/crates/epaint_default_fonts/fonts/egui-icons.txt; original https://github.com/jslegers/emoji-icon-font | MIT (complete copyright and permission text in NOTICE) |
| `epaint_default_fonts/fonts/emoji-icon-font.ttf` | John Slegers | https://github.com/storytold/egui/blob/6d518fc799681571963842f95b55a6b68431b15a/crates/epaint_default_fonts/fonts/emoji-icon-font-mit-license.txt; original https://github.com/jslegers/emoji-icon-font | MIT (complete copyright and permission text in NOTICE) |

## Files

| Path | Author | Source | License |
|---|---|---|---|
| `docs/brand/artcraft-logo.svg` | ArtCraft Team | ArtCraft brand assets | ArtCraft brand terms (`docs/brand/LICENSE-brand.txt`) |
| `docs/brand/artcraft-logo.png` | ArtCraft Team | ArtCraft brand assets | ArtCraft brand terms |
| `docs/brand/artcraft-logo-white.svg` | ArtCraft Team | ArtCraft brand assets | ArtCraft brand terms |
| `docs/brand/artcraft-logo-white.png` | ArtCraft Team | ArtCraft brand assets | ArtCraft brand terms |
| `docs/brand/artcraft-mark.svg` | ArtCraft Team | ArtCraft brand assets | ArtCraft brand terms |
| `docs/brand/artcraft-mark.png` | ArtCraft Team | ArtCraft brand assets | ArtCraft brand terms |
| `docs/brand/artcraft-mark-black.svg` | ArtCraft Team | ArtCraft brand assets | ArtCraft brand terms |
| `docs/brand/artcraft-mark-black.png` | ArtCraft Team | ArtCraft brand assets | ArtCraft brand terms |
| `assets/fonts/NotoSansSC-SoundCraftSubset.ttf` | Google LLC / Noto Project Authors | Noto Sans SC variable font, subset to the UI glyph set and pinned at weight 400 (generated with fontTools by `docs/i18n/tools/subset_web_font.py`) | SIL Open Font License 1.1 (`assets/fonts/OFL.txt`) |
| `assets/fonts/OFL.txt` | Noto Project Authors / SIL | SIL Open Font License 1.1 text | OFL-1.1 |
| `assets/app-icon/icon.svg` | SoundCraft contributors | original (hand-placed SVG paths; placeholder app icon) | MIT OR Apache-2.0 |
| `packaging/macos/dmg/` (all files) | @XusBadia | original (macOS DMG window background and layout, from the app icon; see `packaging/macos/dmg/README.md`) | MIT OR Apache-2.0 |
| `assets/app-icon/soundcraft-1024.png` | SoundCraft contributors | original, rendered from `icon.svg` | MIT OR Apache-2.0 |
| `assets/app-icon/soundcraft-macos-512.png` | SoundCraft contributors | original, rendered from `icon.svg` | MIT OR Apache-2.0 |
| `assets/app-icon/soundcraft.icns` | SoundCraft contributors | original, rendered from `icon.svg` | MIT OR Apache-2.0 |
| `assets/app-icon/soundcraft.ico` | SoundCraft contributors | original, rendered from `icon.svg` | MIT OR Apache-2.0 |
| `assets/app-icon/hicolor/` | SoundCraft contributors | original, rendered from `icon.svg` (16–512 px PNGs and the scalable SVG) | MIT OR Apache-2.0 |
| `assets/app-icon/soundcraft-nightly.png` | SoundCraft contributors | original, rendered from `icon.svg` with the Nightly badge | MIT OR Apache-2.0 |
| `assets/app-icon/soundcraft-nightly-macos-512.png` | SoundCraft contributors | original, rendered from `icon.svg` with the Nightly badge | MIT OR Apache-2.0 |
| `assets/app-icon/soundcraft-nightly.icns` | SoundCraft contributors | original, rendered from `icon.svg` with the Nightly badge | MIT OR Apache-2.0 |
| `assets/app-icon/soundcraft-nightly.ico` | SoundCraft contributors | original, rendered from `icon.svg` with the Nightly badge | MIT OR Apache-2.0 |
| `docs/images/` | SoundCraft contributors | screenshots of SoundCraft rendered from the synthesised demo session | MIT OR Apache-2.0 |

## FreeBSD audio

The FreeBSD build uses [Storytold’s CPAL 0.18.2 fork](https://github.com/storytold/cpal/tree/46a1628163deed5c3304e042897cf061df6e6ab1) (Apache-2.0) with the [pulseaudio 0.3.2 client](https://crates.io/crates/pulseaudio/0.3.2) (MIT). Its licence is in `NOTICE`.
