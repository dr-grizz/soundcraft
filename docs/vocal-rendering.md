# Rendering a vocal

SoundCraft sings one melody at a time, offline. Select a MIDI clip and choose **Window → MIDI Editor → Lyrics…**. You can write and save lyrics before choosing a voice. For sound, choose a sample bank with an `oto.ini` file or a [local singer](#local-singers-and-personal-profiles). Use recordings you have permission to use.

## Write and edit a line

1. Record or draw a melody. Put harmonies on separate clips. Leave empty space for rests.
2. Type the words in **English lyrics**. The table shows the MIDI pitch, which syllable of a word goes on each note, and the sounds to sing. For three notes, try `Hello world`. For four, try `Hello world +`. The extra note holds the vowel of "world" and delays the closing sounds.
3. Use **Apply lyrics** to keep the line and settings in the session. The strip above the piano roll shows each word aligned with its notes. To remove a line, empty the field and choose **Clear lyrics**.
4. For neural singing, use **Voices**. For sample banks, choose **Browse bank…** and select `oto.ini`. **Check voicebank** lists the samples assigned to each note, including missing sounds and approximations (≈). No WAVs are decoded for this check.
5. **Render** saves the line and adds a mono audio track. Mute the instrument or previous take to hear the new one alone. Undo removes the take and restores the previous lyrics together.

Lyrics follow the visible notes of a clip in time order. Changing pitch, duration or tempo preserves the words. After inserting or deleting notes, reopen **Lyrics…** and match the counts before rendering. A changed note count is flagged in the piano roll. A new clip gets its own line.

### Pronunciation

The offline [CMU Pronouncing Dictionary](https://github.com/cmusphinx/cmudict/tree/74790861f652b15e4ac49015a90074ad62a27690) supplies the default US English reading. Capitalization and punctuation have no musical effect. Use apostrophes for contractions. For an unfamiliar name or an alternate reading, replace the word with ARPAbet sounds in brackets. For example, `[R IY D]` and `[R EH D]` give two readings of "read". Spell out numbers. A plus sign needs a preceding syllable.

To replace the sound of just one note, enter an exact sample name in **Override**. Leave it empty to use automatic pronunciation. An override replaces the whole syllable, including any final consonant. **Reset overrides** returns the line to automatic pronunciation.

English banks can provide space-separated phone names such as `hh ah` or `L OW`, separate vowel and consonant samples, and closing pairs such as `ay s`. A simple bank with `ma`, `mi`, `mu` and similar names uses approximate vowels and short consonant attacks. It may sound accented. Missing required samples stop the render and identify the affected note. This is a single-file sample selector with a limited set of alias patterns.

### Recorded pitches and dynamics

If your build includes Studio English, choose **Use Studio English** above the bank path. Otherwise select its `oto.ini` with **Browse bank…**. For [instructions to build the bank](../packaging/voicebanks/studio-english/README.md), see the offline preparation tool. The recordings come from [wik_wav’s singing corpus](https://huggingface.co/datasets/wik-wav/lem-singing-corpus), adapted under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Keep the credits with the audio.

In the MIDI editor, change the velocity of individual notes to shape a phrase. Choose **Check voicebank** to see the recorded pitch and velocity of the main sample in **Layer**. For example, a note at velocity 90 selects the 88 layer. The score sets the final pitch. To hear a change, mute the old take and render again.

| MIDI velocity | Studio English layer | Recorded sample selection |
|---|---|---|
| 1–72 | Soft | 56 |
| 73–100 | Medium | 88 |
| 101–127 | Strong | 112 |

The bank spans nine recorded pitches, MIDI 45 to 69 (110–440 Hz). Each available sustained sound at a given pitch has three different sung samples. Relative loudness and spectral balance determine the layers. They are estimates of vocal effort from one singer’s different vocal colors. Short consonants and releases have a single layer at each available pitch. Very short notes and pitches outside the recorded range can sound less natural.

#### Making a layered timing file

A `#soundcraft-layer` comment starts a group of ordinary timing entries. Its two numbers are the recorded MIDI pitch (0–127) and velocity (1–127). The group continues up to the next directive or end of file.

```text
#soundcraft-layer=57,56
57/Soft/unit_l_aa.wav=l aa,0,85,0,67,20
#soundcraft-layer=57,112
57/Strong/unit_l_aa.wav=l aa,0,95,0,77,22
#soundcraft-layer=61,88
61/Medium/unit_l_aa.wav=l aa,0,93,0,75,21
```

For each alias, the closest recorded pitch wins, followed by the closest velocity. Remaining ties favor lower pitch then lower velocity. The same rule applies independently to each consonant, so a sparse bank can choose a nearby recording. Velocity still affects volume. For UST, rounded intensity selects the layer up to 127 and the original intensity controls volume.

With a layered voicebank, `vocal.preview` reports the input `velocity`, main `layer` and one `sample_layers` entry per item in `samples`. An untagged sample has no layer. Use at most 128 recordings per alias. Two entries with the same alias and layer are an error.

### Phrasing

**Pitch glide** sets the nominal transition time between connected notes, up to 160 ms. A short note limits the bend so its central pitch stays clear. Rests and negative overlaps break the glide. Zero disables glides and the added overlap on unmarked joins. **Clip vibrato** sets the maximum depth in cents on sustained English vowels. It fades in after the attack. Zero turns off automatic vibrato. Manual curves and per-note overrides still apply.

A consonant can start before the beat where there is room. MIDI uses the clip's visible notes, velocities and session tempo map. Playback-only transpose and delay are ignored. UST files retain their own vibrato.

## Vocal Expression

In **Lyrics…**, match the English syllables to the MIDI notes. Click a note number in the table or choose **Vocal Expression** and pick a note from the list. A dot marks each edited note. **Previous note** and **Next note** move through the phrase.

- **Vocal register** moves the sung melody by up to an octave in whole semitones. Try −4 for a lower solo take. The MIDI clip, accompaniment and existing audio stay at their original pitches. Use −12 for the same notes an octave lower if they fit the singer’s range. **Original pitch** resets the offset to zero. The sung range shows the resulting notes before bends and vibrato.
- **Formant** shifts the vowel resonances by up to four semitones in either direction. Start around −1 for a darker sound or +1 for a brighter sound. The MIDI pitch stays the same.
- **Darker in original key** sets **Vocal register** to 0 and **Formant** to −2.5 st for the clip and every note with a tone override. It preserves breathiness, bends and vibrato. Choose **Render** to hear a new take.
- **Breathiness** blends filtered noise into the vowel, following its volume. Try 10–15% first. **Override tone** gives the selected note its own formant and breathiness. Clear it to use the clip settings again.
- **Pitch curve** spans the vowel from start to finish. Its nine points bend the melody by up to 200 cents either way. A semitone is 100 cents. Drag a point vertically, use the value field, or Tab to a point and press ↑ or ↓ for one cent. Hold Shift for ten cents. Double-click a point to zero it. **Scoop**, **Fall** and **Flat** replace the entire curve. The graph shows the manual bend. Glide and vibrato are added during rendering.
- **Override vibrato** gives the note a depth from 0 to 100 cents, a rate from 2 to 10 Hz and a start from 0 to 95% of the vowel. Try 30 cents at 5.3 Hz starting 35% into a long last note. Zero depth turns off vibrato on this note even with clip vibrato turned up.
- **Reset note** clears this note’s curve and both overrides. **Reset tone** clears only the clip formant and breathiness.

**Apply expression** stores the edits with the lyrics without needing a voicebank. Save the session to keep the changes. **Render** commits the same edits and creates a new take. Mute the previous take before comparing. The edits follow note numbers in time order, so check their placement after adding, removing or reordering notes. Clearing the lyrics also removes the expression settings.

## Local singers and personal profiles

On desktop, **File → Import → Render Vocal → Voices** opens the library even without a selected clip. To sing, select a single MIDI melody and open **Window → MIDI Editor → Lyrics… → Voices**. Choose a singer, leave **Voice conversion** set to **Off** to hear that singer directly, and choose **Render**. Each take gets its own track. Singing with neural voices requires the [optional local runtime](../packaging/vocal-runtime/README.md).

| Choice | What you need | What it does |
|---|---|---|
| Sample bank | An `oto.ini` bank such as Studio English | Uses recorded syllables and the native expression controls. |
| DiffSinger | A compatible English ONNX bank | Sings the lyrics and pitch curve. Formant shift and breathiness depend on support in the acoustic model. |
| SoulX | A profile with matching MIDI and lyrics | Sings the score using the profile recording, pitch curve, vibrato, glides and note gain. Direct synthesis has no separate formant or breathiness input. |
| Voice conversion | Any saved profile | Uses the rendered vocal as a guide for SoulX. Timing, articulation and pitch can change slightly. |

### Add a singer

Extract a trusted DiffSinger bank to a permanent local folder. In **Add singer**, enter a unique library name, browse to the top-level `dsconfig.yaml` and choose **Register singer**. SoundCraft checks the configuration and records its location. Moving the folder breaks the registration. Try a short render to verify model compatibility. **Check voicebank** only checks the phoneme inventory for DiffSinger.

This version supports English ARPAbet banks with a local ONNX acoustic model and matching bundled vocoder. It uses the first speaker embedding when present, plus compatible duration, pitch and expression models supplied by the bank. Clear sample overrides and use bracketed pronunciation for neural singers. For one tested bank, see [CHiAKi 1.8.1 and the creator’s terms](https://chiaki.ch/en/character/chiaki). Keep the voicebank and its terms together. Credit CHiAKi as the vocal or guide vocal as appropriate.

### Shape English pronunciation and phrasing

Choose **DiffSinger · CHiAKi** under **Voices**, set **Voice conversion** to **Off**, and use **Check voicebank**. For automatic words, longer notes separate the stop and R in “drift” and “truth” when the bank has both sounds. Faster notes can use the bank’s combined `DR` and `TR` sounds. The singer can also use an unstressed `AX` (schwa). The check shows the sounds selected for that singer.

Compare “thin” with “sin” and “then” with “den.” The unvoiced `TH` uses a softer stream of air than S. The voiced `DH` keeps the singer’s low harmonics. Bracketed pronunciations stay literal, so you can type `[TH IH N]` for “thin” or `[DH EH N]` for “then.”

Try “three” and “free” on the same note. In “three” (`TH R IY`) and “through” (`TH R UW`), the singer gives the R more time by shortening a long TH and tapering the hiss into the R. This keeps the vowel on the beat. The F in “free” keeps its own timing and sound.

Consonants can begin just before the beat so the vowel arrives on time. If a clip starts directly on the first note, the attack stays inside that note. A plus sign extends one vowel across connected notes. Use a longer note to give a dense cluster room.

In **Vocal Expression**, adjust **Pitch glide** for the joins between notes. Short separations up to the glide time (at most 65 ms) can connect. A written break between a final T or D and an initial Y stays separate. Longer gaps leave room for a breath and the next consonant. Where the bank supplies pitch prediction, the singer can bend the transition by up to 55 cents on top of the drawn curve. Set glide to zero to turn off that motion and keep short breaks. Re-render after changes. Existing audio stays unchanged.

### Make a private profile

1. Prepare **3–20 seconds** of dry solo singing you own or have permission to use. Avoid accompaniment, noise, reverb and clipped peaks. Choose **Create profile**, enter a new name and browse to the recording.
2. For conversion, leave the matching clip checkbox clear. For direct singing, first save a MIDI clip with the same notes, timing and lyrics as the recording. Select it, then check **Recording matches this clip’s saved lyrics and timing**. The recording must begin at the clip origin. SoundCraft checks duration within half a second, so verify the actual alignment by ear.
3. Choose **Save profile**. Pick it under **Voice conversion** to change a guide singer, or select its **SoulX** entry to sing a new line if the profile has a score.

SoundCraft saves a level-adjusted 24 kHz mono copy and optional timing and pronunciation data. The recording guides inference each time. No model is trained or uploaded. Treat the library as private. On macOS it lives in `~/Library/Application Support/SoundCraft Vocals/Voices`. To remove a profile or registration, move its subfolder under `Personal` or `Banks` out of the library, then choose **Refresh**. The source recording and previously rendered takes stay where they were. Library changes are separate from session Undo.

### Phrase limits and commands

Use monophonic English lines up to 30 seconds from clip start to last note, pitches 24–108, and notes of at least 40 ms. Dense consonant groups can require longer notes. Split longer melodies across clips. Conversion accepts up to 30 seconds of audio including any preroll. These commands are for the local CLI or desktop. Confined automation cannot use installed singers, reference recordings or workers.

```sh
soundcraft-cli run --in Song.scraft --cmd 'vocal.library={}'
soundcraft-cli run --in Song.scraft --cmd 'vocal.install={"name":"Singer","path":"/voices/Singer/dsconfig.yaml"}'
soundcraft-cli run --in Reference.scraft --cmd 'vocal.profile={"name":"Morning","path":"/recordings/Morning.wav","clip":2}'
soundcraft-cli run --in Song.scraft --cmd 'vocal.render={"clip":2,"diffsinger":"Singer"}' --save Direct.scraft
soundcraft-cli run --in Song.scraft --cmd 'vocal.render={"clip":2,"soulx":"Morning"}' --save Profile.scraft
soundcraft-cli run --in Song.scraft --cmd 'vocal.render={"clip":2,"diffsinger":"Singer","convert":"Morning"}' --save Converted.scraft
```

The examples assume MIDI clip 2 already has saved lyrics in each session. Omit `clip` on `vocal.profile` for a conversion-only reference. On `vocal.render`, select one of `oto`, `diffsinger` or `soulx`. The CLI can also apply `convert` to a sample-based UST or alias take.

## Other inputs

**File → Import → Render Vocal** opens the same window. With one MIDI clip selected, **Sample aliases** accepts one repeating alias or one comma-separated alias per note. For example, `la, li, lu` sings three notes. Spaces within an alias are preserved. Exact aliases bypass the English dictionary and leave saved lyrics intact.

## From a UST score

Set the edit selection to the point where the score should begin. Choose **File → Import → Render Vocal** and select **UST file** if a MIDI clip is selected. Browse to the score and the voicebank’s `oto.ini`, then click **Render**. The UST supplies the tempo, note durations, pitches, rests (`R`), intensity and vibrato. Each sung lyric must match an alias exactly. The renderer reads UTF-8 and Shift-JIS.

## Editing and saving

Rendering runs in the background. The result is one mono clip on a new audio track. Undo removes the entire take. A saved session includes the rendered audio, so playback works without the voicebank. Keep the original score and samples to render another take. Edit the MIDI or UST and render again, then mute or remove the previous take. Edits do not update the audio automatically.

## Command line

For a session containing a three-note MIDI clip numbered 2, preview the pronunciation and render it with

```sh
soundcraft-cli run --in Song.scraft \
  --cmd 'vocal.preview={"clip":2,"lyrics":"Hello world","oto":"singer/oto.ini"}' \
  --cmd 'vocal.lyrics={"clip":2,"lyrics":"Hello world","transition_ms":64,"vibrato_cents":18}' \
  --cmd 'vocal.render={"clip":2,"oto":"singer/oto.ini"}' \
  --save Take.scraft --bounce Take.wav
```

Pass `lyrics` directly to `vocal.render` for a single undoable operation. Supply `overrides` as an array with one slot per syllable, using empty strings for automatic sounds. Call `vocal.preview` with just the clip ID to read its saved line. Render a UST with `{"ust":"song.ust","oto":"singer/oto.ini"}` or use `{"clip":2,"aliases":["la"],"oto":"singer/oto.ini"}` to repeat one sound. All render forms accept an optional `at` in session samples.

To lower the sung melody by four semitones and shape the third note of a clip that already has English lyrics, use

```sh
soundcraft-cli run --in Take.scraft \
  --cmd 'vocal.lyrics={"clip":2,"expression":{"register":-4,"tone":{"formant":-0.7,"breathiness":10},"notes":{"3":{"pitch_cents":[-40,-12,0,4,0,0,0,-10,-32],"vibrato":{"depth_cents":30,"rate_hz":5.3,"start_pct":35}}}}}' \
  --cmd 'vocal.preview={"clip":2}' --save Shaped.scraft
```

The optional `expression` object replaces the previous expression settings. Omit it to retain them, or supply `{}` to reset them. Note keys start at 1. Each note can also specify its own `tone` object. Use `vocal.preview` to read the settings before changing one note. The renderer accepts the same object on `vocal.render`. `register` takes an integer from −12 to 12 and defaults to zero. Each matched `vocal.preview` row gives the original `pitch` and the transposed `sung_pitch` in MIDI numbers. Sample layers follow the sung pitch. Keep all sung notes in the range 24–108. A singer’s useful range may be narrower.

## Sample bank limits

- One timing file per render. For untagged aliases, the first duplicate wins. Tagged recordings take priority. Use relative WAV paths inside the bank folder.
- Use steady, pitched samples with a clear vowel after the fixed consonant. Expression controls apply to English MIDI lines. Sample alias and UST inputs keep their own rendering behavior. Use layer directives for multiple pitches. Prefix maps are unsupported.
- A take accepts up to 4,096 events, MIDI pitches 24–108, up to 30 seconds per note and 32 million output frames before preroll. At 48 kHz that is about 11 minutes.
- Each take uses the source recording’s level. If the recording is quiet, adjust clip gain after rendering.

## Implementation

[Kamafeu](https://github.com/studiopomar/kamafeu/tree/b2d8d11b023ef26bcf22db0e7489bd5716193500) supplies Rust libraries for the UST reader, note and vibrato model, and Andromeda gain envelopes and mixing. SoundCraft decodes samples at the session rate. The [vocal crate](../crates/vocal/src/lib.rs) uses YIN pitch detection and time-domain pitch-synchronous overlap-add to change pitch and duration independently. The [engine command](../crates/engine/src/cmd/vocal.rs) places a take only after synthesis succeeds and verifies that the MIDI score still matches the worker’s input. No external singer application or audio service is required.
