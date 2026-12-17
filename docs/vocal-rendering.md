# Rendering a vocal

SoundCraft sings one melody at a time, offline. Select a MIDI clip and choose **Window → MIDI Editor → Lyrics…**. You can write and save lyrics before choosing a voice. For sound you need a folder of recorded syllables and a timing file named `oto.ini`. Use recordings you have permission to use.

## Write and edit a line

1. Record or draw a melody. Put harmonies on separate clips. Leave empty space for rests.
2. Type the words in **English lyrics**. The table shows the MIDI pitch, which syllable of a word goes on each note, and the sounds to sing. For three notes, try `Hello world`. For four, try `Hello world +`. The extra note holds the vowel of "world" and delays the closing sounds.
3. Use **Apply lyrics** to keep the line and settings in the session. The strip above the piano roll shows each word aligned with its notes. To remove a line, empty the field and choose **Clear lyrics**.
4. Choose **Browse bank…** and select `oto.ini`. **Check voicebank** lists the samples assigned to each note, including missing sounds and approximations (≈). No WAVs are decoded for this check.
5. **Render** saves the line and adds a mono audio track. Mute the instrument or previous take to hear the new one alone. Undo removes the take and restores the previous lyrics together.

Lyrics follow the visible notes of a clip in time order. Changing pitch, duration or tempo preserves the words. After inserting or deleting notes, reopen **Lyrics…** and match the counts before rendering. A changed note count is flagged in the piano roll. A new clip gets its own line.

### Pronunciation

The offline [CMU Pronouncing Dictionary](https://github.com/cmusphinx/cmudict/tree/74790861f652b15e4ac49015a90074ad62a27690) supplies the default US English reading. Capitalization and punctuation have no musical effect. Use apostrophes for contractions. For an unfamiliar name or an alternate reading, replace the word with ARPAbet sounds in brackets. For example, `[R IY D]` and `[R EH D]` give two readings of "read". Spell out numbers. A plus sign needs a preceding syllable.

To replace the sound of just one note, enter an exact sample name in **Override**. Leave it empty to use automatic pronunciation. An override replaces the whole syllable, including any final consonant. **Reset overrides** returns the line to automatic pronunciation.

English banks can provide space-separated phone names such as `hh ah` or `L OW`, separate vowel and consonant samples, and closing pairs such as `ay s`. A simple bank with `ma`, `mi`, `mu` and similar names uses approximate vowels and short consonant attacks. It may sound accented. Missing required samples stop the render and identify the affected note. This is a single-file sample selector with a limited set of alias patterns.

### Phrasing

**Pitch glide** sets the nominal transition time between connected notes, up to 160 ms. A short note limits the bend so its central pitch stays clear. Rests and negative overlaps break the glide. Zero disables glides and the added overlap on unmarked joins. **Vibrato** sets the maximum depth in cents on sustained English vowels. It fades in after the attack. Zero keeps pitch steady outside glides.

A consonant can start before the beat where there is room. MIDI uses the clip's visible notes, velocities and session tempo map. Playback-only transpose and delay are ignored. UST files retain their own vibrato.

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

## Current limits

- One timing file per render. The first entry for a duplicate alias wins. Use relative WAV paths inside the bank folder.
- Use steady, pitched samples with a clear vowel after the fixed consonant. Continuous pitch curves, prefix maps and automatic selection between multiple recorded pitches are outside this first version.
- A take accepts up to 4,096 events, MIDI pitches 24–108, up to 30 seconds per note and 32 million output frames before preroll. At 48 kHz that is about 11 minutes.
- Each take uses the source recording’s level. If the recording is quiet, adjust clip gain after rendering.

## Implementation

[Kamafeu](https://github.com/studiopomar/kamafeu/tree/b2d8d11b023ef26bcf22db0e7489bd5716193500) supplies Rust libraries for the UST reader, note and vibrato model, and Andromeda gain envelopes and mixing. SoundCraft decodes samples at the session rate. The [vocal crate](../crates/vocal/src/lib.rs) uses YIN pitch detection and time-domain pitch-synchronous overlap-add to change pitch and duration independently. The [engine command](../crates/engine/src/cmd/vocal.rs) places a take only after synthesis succeeds and verifies that the MIDI score still matches the worker’s input. No external singer application or audio service is required.
