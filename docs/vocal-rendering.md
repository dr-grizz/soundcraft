# Rendering a vocal

This desktop build sings one melody at a time from a folder of recorded syllables. You need a voicebank containing an `oto.ini` timing file and the WAV files it names. Each alias in that file identifies a sound the singer can make. For example, the line `voice.wav=la,0,80,-350,50,20` makes the syllable `la` available. Use a bank you have permission to use.

## From the piano roll

1. Record or draw notes on a MIDI track. Leave space between notes for rests. Overlapping notes need separate takes.
2. Select one MIDI clip in the edit window. Choose **File → Import → Render Vocal** and leave **Selected MIDI clip** selected.
3. Under **Syllables**, enter a single alias such as `la` for the whole melody, or a comma-separated list such as `la, li, lu` for three notes. Spaces within an alias are preserved.
4. Choose **Browse bank…**, select the bank’s `oto.ini`, and click **Render**.

The vocal follows the clip’s visible notes, velocities and the session tempo map. It ignores live playback effects, including track transpose and delay. A consonant can begin just before the beat where space permits. Mute the original instrument to hear the vocal alone.

## From a UST score

Set the edit selection to the point where the score should begin. Choose **File → Import → Render Vocal** and select **UST file** if a MIDI clip is selected. Browse to the score and the voicebank’s `oto.ini`, then click **Render**. The UST supplies the tempo, note durations, pitches, rests (`R`), intensity and vibrato. Each sung lyric must match an alias exactly. The renderer reads UTF-8 and Shift-JIS.

## Editing and saving

Rendering runs in the background. The result is one mono clip on a new audio track. Undo removes the entire take. A saved session includes the rendered audio, so playback works without the voicebank. Keep the original score and samples to render another take. Edit the MIDI or UST and render again, then mute or remove the previous take. Edits do not update the audio automatically.

## Command line

The desktop dialog and the CLI both use `vocal.render`. With a score and voicebank in the current working directory, run

```sh
soundcraft-cli run --cmd 'vocal.render={"ust":"song.ust","oto":"singer/oto.ini"}' --save Song.scraft --bounce Song.wav
```

For a session containing MIDI clip 2, run

```sh
soundcraft-cli run --in Song.scraft --cmd 'vocal.render={"clip":2,"aliases":["la"],"oto":"singer/oto.ini"}' --save Take.scraft
```

Both forms accept an optional `at` position in session samples. The returned `start` includes any consonant preroll.

## Current limits

- One timing file per render. The first entry for a duplicate alias wins. Use relative WAV paths inside the bank folder.
- Use steady, pitched samples with a clear vowel after the fixed consonant. Unvoiced effects, automatic pronunciation, pitch curves, prefix maps and automatic selection between multiple recorded pitches are outside this first version.
- A take accepts up to 4,096 events, MIDI pitches 24–108, up to 30 seconds per note and 32 million output frames before preroll. At 48 kHz that is about 11 minutes.
- Each take uses the source recording’s level. If the recording is quiet, adjust clip gain after rendering.

## Implementation

[Kamafeu](https://github.com/studiopomar/kamafeu/tree/b2d8d11b023ef26bcf22db0e7489bd5716193500) supplies Rust libraries for the UST reader, note and vibrato model, and Andromeda gain envelopes and mixing. SoundCraft decodes samples at the session rate. The [vocal crate](../crates/vocal/src/lib.rs) uses YIN pitch detection and time-domain pitch-synchronous overlap-add to change pitch and duration independently. The [engine command](../crates/engine/src/cmd/vocal.rs) places a take only after synthesis succeeds and verifies that the MIDI score still matches the worker’s input. No external singer application or audio service is required.
