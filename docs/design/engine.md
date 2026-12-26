# Engine

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-25 |
| Applies to | The portable crate `vave-engine`, of which every step in Section 15 exists except 15 and a part of 17: tracks, instruments, voices, inserts, sends, mixer, and safety limiter |

## Abstract

The engine turns the events of the sequencer into sound. Each track holds its modulation, one instrument, three inserts, and its channel, and shares nothing with the other tracks, so any core can render it. A mixer adds the tracks, runs the shared delay and reverb, and limits the output. Replaced voices, instruments, and inserts fade out, and all memory has a fixed size. This document covers the first playable version and names the places where later features fit.

## 1. Introduction

The owner decided on 4 tracks at most (OD-4), 3 inserts and shared sends (OD-6), the instruments (OD-10 to OD-13), three values per note (OD-16), glide with two curves (OD-27, OD-47), one break track at most (OD-49), 4 sounding drum hits (OD-50), a control tick that may last 64 frames (OD-51), and 2 drum tracks at most (OD-52). Depth of sound design comes before tracks and voices (OD-5).

On 2026-12-23, the owner also decided on at most 4 modulators per track (OD-55), with 32 connections and 4 macros (OD-43), 3 inserts (OD-6), and 8 configurable drum hits (OD-12) as before, and on physical modelling as the fourth synthesizer engine after virtual analogue, FM, and wavetable (OD-57). The 4 scenes (OD-56) and 4 projects (OD-58) of that day do not affect the engine. OD-63 gives a drum hit noise as an alternative to a recording, and parameters for a separate decay of the recording or noise, the FM feedback of the tone, and a choke. On 2026-12-24, the owner accepted the sound of separate models for the drums of two analogue machines (OD-93).

Everything else here is a proposal. Section 3 of `docs/design/architecture.md` holds the decisions, and its Section 5 the proposals cited as PROP.

The scope is the first playable version (Section 5 of `docs/design/roadmap.md`). HW, RT, and TEST numbers refer to `docs/rust-coding-standards.md`. The mailbox between the cores, the audio interrupt, and the screen are out of scope.

The estimates of the cost are in Section 5.5 of `docs/design/benchmark.md` and Section 6 of `docs/design/modulation.md`. They are not repeated here, because measurements will replace them.

## 2. Terminology

Section 2 of `docs/design/architecture.md` defines block, control tick, track, insert, send, and glide. Section 2 of `docs/design/modulation.md` defines module, normalized value, and scope. In this document, a tick is a control tick.

- voice: The state that plays one note. It has a `VoiceIndex` of `vave-mod`.
- hit: One of the 8 configurable sounds of a drum kit, and also a voice that plays it.
- drum model: A kernel of `vave-dsp` that follows the circuit of one group of drum sounds (Section 4.3.1).
- model entry: An entry of the parameter `Sample` that selects a drum model with the constants of one machine.
- recording: Compressed samples in flash, for a break or a drum hit.
- chop: A part of a recording that a note of the sampler plays (Section 4.2).
- sampler engine: One way in which the sampler turns a chop into sound (Section 4.2.7). The word engine alone means the crate `vave-engine`, and a synthesizer engine is a kind of synthesis (Section 4.6).
- tail: A replaced chop while it fades out. It has no `VoiceIndex` and reads no parameters.
- ring-down: The signal in which the hits of a drum kit end, and the voices that a plan ends in the other instruments (Sections 5.6 and 10.1).
- takeover: A new note that continues in a sounding voice, without a tail.
- frozen: Keeping the last parameter values and reading no new ones.
- unit of work: A part of the engine that one core runs from start to end.

## 3. Structure

### 3.1. Parts

| Part | Content | Reads from another part |
| --- | --- | --- |
| `Track`, 4 times | `TrackModulation`, instrument, inserts, channel, and its output block | Nothing |
| `Sum` | The gains with which each track goes to the master and to the sends, with mute, solo, and throws | The output of all tracks |
| `DelaySend`, `ReverbSend` | A kernel, its return level, and its block | The sum |
| `Master` | Master level and safety limiter | The sum and both sends |

`Mixer` holds the last three rows. The crate uses `vave-dsp`, `vave-mod`, and `vave-seq`, because `BlockOutput` and its events belong to `vave-seq`. The rejected alternative was an event type of the engine, which the firmware would have to fill by copying every event.

### 3.2. Order of a Tick

`Track::render` first applies a new patch and the changes of the block (Section 9). It then repeats these steps for each tick:

1. Take the events from `BlockOutput::events` in their order. Apply a patch change, a jump, a clip start, and a segment to `TrackModulation`.
2. For a note end or a note start, choose the voice (Section 5), call `note_off`, `end_voice`, or `note_on`, and store the frame in the voice. No sound is computed yet.
3. Call `TrackModulation::tick` with the position at the end of the tick.
4. Read the values and render the instrument into one tick of stereo sound.
5. Run the inserts in the order of their slots, and then the level and pan of the channel.
6. End each voice in `vave-mod` whose envelope has finished.

The private type `Chain` in the module `track` holds these steps. `Chain::start_block` does what comes before the first tick, and `Chain::apply` handles one event. The plan of Section 10.1 fits into these two places. The first can end voices before the events, and the second can refuse a new note and count it as dropped. Neither does so yet, and `TrackInput` has no field for a plan.

A voice renders the part of the tick before its stored frame with its old settings and the rest with the new ones. A note therefore starts and ends on its exact frame, although parameters change once per tick.

### 3.3. Length of the Tick

One constant, `TICK_FRAMES` of `vave-dsp`, sets the length of the tick. `vave-engine` uses it for every buffer, ramp, and time step and contains no other number for it. The ramps of `vave-dsp` last one tick too. A shorter ramp would end before the next tick and then rest, so every moving parameter would advance in stairs.

## 4. Instruments

### 4.1. Shared Interface

`Instrument` is an enum with the variants `Empty`, `Sampler`, `Kit`, and `Synthesizer`. FM, wavetable, and physical modelling become further variants (Section 4.6). An enum has a fixed size and needs no allocation. The rejected alternative was a trait object, which needs a place of unknown size.

Each variant has these functions, with the same names and arguments:

```rust
fn note_on(&mut self, start: NoteStart, modulation: &mut TrackModulation) -> Placement;
fn note_off(&mut self, end: NoteEnd, modulation: &mut TrackModulation);
fn render(&mut self, context: &TickContext<'_>, report: &mut TrackReport, left: &mut TickBuffer, right: &mut TickBuffer);
fn finish_tick(&mut self, modulation: &mut TrackModulation);
fn limit_voices(&mut self, count: u8, modulation: &mut TrackModulation);
```

- The sampler differs in two ways (proposal). Its `note_on` also takes the recordings, because only they show whether a chop can play (Section 4.2.2). It has no `limit_voices`, because its limit is always one chop. The track gets the recordings in `TrackInput`, which it does not own, so it can lend them to `note_on` while it changes its instrument and its modulation.
- `Placement` comes from the choice of the voice (Section 5.1) and is `Started`, `Dropped`, or `Silent`. `Started` names the voice and says whether it was free, sounded, or would have started another note in the same tick. In the last case, that other note is lost. `Placement::has_lost_note` covers both ways to lose a note, and the track counts one dropped note for each (proposal).
- `TickContext` holds the `TrackModulation`, the recordings, and the tempo in quarter notes per frame. `with_loops` adds the loops of Section 4.3.3, without which a hit of `Metal` is silent. `TickBuffer` is `[f32; TICK_FRAMES]`. `render` writes over both buffers.
- `render` gets the report as an argument of its own, because only the tick shows whether a recording is missing (proposal). It counts one `Fault::SilentRecording` in the first tick of such a note. The sampler already drops a note without a recording in `note_on`, so it counts this fault only if the recording disappears between `note_on` and the tick. The rejected alternative was a report inside `TickContext`, which would make the context mutable for one counter.
- `limit_voices` serves the case of overload (Section 10). The track is to call it before the events of the first tick of a block, which comes with step 15. `Kit::end_hit` ends the hit of one voice, in the ring-down, and lowers no limit (Section 4.3.5).
- `note_values` of the module `note` turns a `NoteStart` into the `NoteValues` for `vave-mod`, and `pan_gains` gives the two gains of Section 7.4 for the pan of a voice and of its note. `ParameterTable` of the module `context` holds the places of the parameters of a module. All three instruments use them (proposal).
- `note_on` chooses the voice before the tick is computed. All other parameters of the sound, and the recordings of the kit, are read afterwards in `render`, so a value that a lane sets on the step of the note already applies to it.
- The choice of the voice itself needs `Voices` of the synthesizer earlier. `TrackModulation::next_choice` gives the value that this list has after the next tick, with the segments that the events of this tick have set (proposal). It works because no modulator moves a list.
- A note at level 0 starts nothing, replaces nothing, and is `Silent`. It does not count as dropped, because the pattern asks for silence (proposal). The note of a chop that is not set is `Silent` too. Otherwise the counter of faults would fill up while a user sets the first chops.
- `note_on` of a note that is dropped or silent leaves the sounding notes alone. A repeat of the same number is different, because the sequencer ends the sounding note of that number first, in the same frame. The old note therefore gets its release, also if the repeat has level 0 or comes too early to start.
- `Sampler` and `Synthesizer` have the constructor `new(patch: &Patch)`, which finds the places of their parameters in the patch and starts without a sounding voice. The patch holds the module of the instrument, and a parameter that it does not declare counts as 0 (proposal). `Synthesizer::EMPTY` and `Synthesizer::follow` do the same in two steps, for a synthesizer that is made in its place (Section 11). `Kit::new` is `const` and takes no patch, because the parameters of the kit follow each other in the patch, and `render` finds the first one in each tick. `Track::new` stays `const`, because its slots start as `Empty`.
- `table_size` calculates the size of a `ParameterTable` from the descriptor of the module, at compile time. A number can be larger than the number of parameters: the kit has 121 parameters and needs 127 places.
- `Voices::note_off` also returns a voice that is leaving, because its note can end while it fades out. The instrument does not give such a voice its normal release.

A voice computes one channel, and its level and pan then place it in the stereo field. `Filter::process_mono` and `StereoGain` of `vave-dsp` do both for one channel.

### 4.2. Sampler

The owner named this instrument (OD-90). It plays the breaks, and a recording is still called a break where it is one.

The number of a note selects one of 16 chops. A chop is a part of a recording with a start and an end of its own (OD-91, OD-92). The sounding chop also stops when its note ends, or when another note starts a chop. A repeat of its own number always ends it, and then starts a chop if Section 5.2 allows it.

- One chop sounds at a time, and the one that it replaces fades out as a tail. These are the 2 voices of OD-10. `vave-mod` sees one voice, because a tail reads no parameters.
- With `Keep pitch`, the speed of the decoder is the sample rate of the recording divided by `SAMPLE_RATE`. With `Follow tempo`, it is length x q / (4 x bars), where q is the number of quarter notes per frame, so the whole recording would last as many bars as it states (OD-11). A chop therefore takes the tempo from the bars of its recording and not from its own length.
- The parameter `Pitch` multiplies both speeds by 2^(p / 12), and the limits of `Speed` apply last.

#### 4.2.1. Format of the Recordings

Breaks are stored in 3 bits per sample (OD-64) and drum hits in 4 bits. The owner compared the formats on breaks only, so drum hits stay as they are until a listening test covers them.

| | 3 bits | 4 bits |
| --- | --- | --- |
| Decoder in `vave-dsp` | `three_bit::Decoder` | `decoder::Decoder` |
| Block | 192 bytes, 505 samples | 256 bytes, 505 samples |
| Header | The first sample in 16 bits, signed, with the low byte first, and the index of the step size in 8 | The same, and a byte that is 0 |
| Codes | 63 groups of 3 bytes with 8 codes each. The bytes of a group form a number of 24 bits with the low byte first, and the first code is in its lowest bits. | 252 bytes with 2 codes each, the first code in the lowest bits |
| Bits per sample, with the header | 3.04 | 4.06 |

The decoders compute each sample from the last one, as IMA ADPCM does [IMA]:

1. The top bit of a code is the sign. If it is set, the distance is subtracted.
2. The distance is the sum of step >> 3 and, for each set bit of the other three from the highest down, of step, step >> 1, and step >> 2. Each shift drops its fraction before the sum.
3. The new sample is limited to 16 bits.
4. The index of the step size falls by 1 if the bit after the sign is not set. Otherwise it rises by 2, 4, 6, or 8, in the order of the two lowest bits. It is limited to the range from 0 to 88.

A header with an index above 88 is an error.

A code of 3 bits is one of 4 bits whose lowest bit is left out and counts as 0. Both decoders therefore share the table of 4 KiB that gives the distance and the next step size for each code, and bytes of 0 decode to exact silence. In a trial on 8 breaks at 22.05 kHz with the search of `vave-samples`, the median noise lay 20.1 dB below the signal. The distances and index changes of the 3-bit form of IMA ADPCM gave 18.6 dB. They would also need a table of their own, and bytes of 0 would drift.

A block of 505 samples has these advantages:

- An exact start at any sample costs up to 504 samples more, as in the 4-bit format. A block of 256 bytes would hold 673 samples and cost up to 672.
- The place of a sample in the data differs between the formats only in the size of a block.
- A block fills 3 cache lines of 64 bytes if the data starts at a multiple of 64.

Smaller blocks were rejected, because each header takes the space of 8 samples.

Both formats in one image cost about 1 KiB of code and no second table. Section 5.5 of `docs/design/benchmark.md` compares the cycles of the decoders.

`Recording` holds samples of either format:

- `Recording::new` takes the format from its caller. The length cannot show it, because 768 bytes are whole blocks of both.
- It holds the type `Samples` of the module that decodes the format. Both types work in the same way and give the same errors, and both decoders play silence after the last sample.
- `render_three_bit` and `render_four_bit` each take the decoder of their format. For a recording of the other format, they give silence and the error `RecordingError::Format`. `format` tells the format before a note starts.

The proposal is one type of decoder for each instrument, so that no voice needs a branch for the format. Breaks then have 3 bits and drum hits 4, and an instrument refuses the other format. If the owner accepts 3 bits for drum hits (question 13 in Section 16), the kit changes its decoder.

Breaks are made with noise shaping of 0.5 and without added treble (`--shaping 0.5`), which the owner weakly preferred (OD-64). Shaping moves noise from high to low frequencies. Drum hits in 4 bits have neither, because nobody has heard them with it (question 12 in Section 16).

The recipe `just samples` turns a part of a WAV file into either format. It sums the channels, fades the end of the part, and sets its loudest sample to -1 dBFS. Two bars that are cut one by one, such as those of Think, therefore lose their relative level. The recipe prints the gain, so that a level in the instrument can restore it.

For a loop, the recipe moves the sample rate by up to 2%, so that the last block is full and needs no silence. It refuses a part that would need more. For a sound that does not loop, such as a drum hit, `--pad` keeps the rate and fills the last block with silence, which the decoder does not play. The fade at the end is needed because users play single chops: a sound that runs over the bar line ends with the part, and nothing of it is mixed into the start.

#### 4.2.2. Chops

A chop names a recording, its first sample, and the sample after its last one. Start and end are exact to one sample. The owner sets them by hand (OD-91), because a drummer does not play on an even grid. The next table counts the hits of each recording against sixteenths that start at its first hit, at the original tempo (measured by this project). The measurement is unsure for quiet hits:

| Recording | Hits | More than 10 ms early | More than 10 ms late | Median |
| --- | --- | --- | --- | --- |
| Amen, bars 2 to 4 | 40 | 4 | 21 | +11 ms |
| Think, bar 1 | 14 | 1 | 5 | +1 ms |
| Think, bar 7 | 16 | 3 | 7 | +7 ms |
| Soul Pride, bars 3 and 4 | 22 | 5 | 12 | +11 ms |
| Apache, bar 2 | 16 | 2 | 7 | +8 ms |
| Hot Pants, bars 1 and 2 | 31 | 0 | 22 | +15 ms |
| Funky Drummer, bar 1 | 16 | 2 | 6 | +5 ms |

With equal parts, the attack of an early hit therefore belongs to the part before it. The design of the chops is a proposal in these points:

- The 16 chops belong to the instrument of the track, beside its `Patch`, and all clips of the track share them. The rejected alternative was a parameter for each value. A `Norm` has 32,768 steps, too few for a recording of 113,500 samples, and 48 more parameters would take places that modulators can use. The chops are therefore not automated in the first version.
- `Chops` takes 192 bytes.
- `Chop::new` refuses a chop with fewer than 256 samples, with its end before its start, or with an end above 2^24 - 1. Chops may overlap, and a change of one changes no other.
- The recordings that a chop can name are the breaks of the firmware, counted from 0, at most 64.
- The number of a recording is fixed and is never used again for another one, because projects store it. This rule covers the numbers of chops and those of the parameter `Sample` in the drum kit (Section 7.2). A new recording comes at the end. A removed one leaves a placeholder under its number: a recording with one block of silence in the format of its instrument, because `Recording::new` refuses one without samples (proposal). It takes 192 bytes for a break and 256 for a drum hit.

`Sampler::note_on` decides from the chop what the note does:

| Case | Result |
| --- | --- |
| The chop is not set | `Placement::Silent`, and the sounding chop goes on |
| The number of the note is 16 or more | `Placement::Dropped`, and the sounding chop goes on |
| The recording is missing, has 4 bits, or ends before the start of the chop | The same |
| The recording ends before the end of the chop | The chop ends with its recording |

If the note repeats the number of the sounding chop, that chop gets its release in every one of these cases, because the sequencer ends the old note first (Section 4.1).

The rejected alternative was to find a missing recording in `render`, when the sounding chop has already given way and its note end is forgotten.

A sounding chop keeps the recording, the start, and the end that it had when its note started. An editor that moves them therefore plays the chop again to let the user hear the change. The proposal for the firmware has these rules:

- CPU0 holds the project and sends each changed chop with the job of the next block. CPU1 calls `Chops::set` before the notes of that block. A loaded project sends all 16.
- A pressed key is a live note, also while playback is stopped. It replaces the chop of the clip, and the next note of the clip replaces it. The clip goes on while the editor is open.
- While a start or an end moves, the editor plays the chop again at most every 100 ms, and once more after the last change.

`Chops::divide` fills the table with equal parts of one recording, from its start on. The user chooses their length:

| Length | Chops in a bar | Bars in 16 chops |
| --- | --- | --- |
| `Sixteenth` | 16 | 1 |
| `Eighth` | 8 | 2 |
| `Quarter` | 4 | 4 |

A recording has 1 to 4 bars of 4 quarter notes each, which `Recording::new` takes, because bars that follow each other are one recording (OD-65). Chops that are left over are not set. A drum hit states 1 bar, which has no meaning for it. Parts that play in their order at the tempo of the recording keep the timing of the drummer, apart from the fade at each end.

Recordings are stored whole, without shorter tails. The owner heard three ways to cut the tails of equal parts and found all of them choppy (OD-64 in Section 3 of `docs/design/architecture.md`). They would have saved 6 to 17% of the space.

#### 4.2.3. End of a Chop

A chop fades out before its end over the 256 frames of `FadeOut`. Nothing from the end on is ever heard, so the user can set the end right before a hit. The fade begins at a control tick. At a constant speed, the chop is therefore silent up to 31 frames (0.7 ms) before its end, plus the rounding of a frame, and never after it. The rejected alternative was a fade that begins at the end, because it would play the attack of the next hit.

A rising pitch shortens the rest of a chop while its fade already runs. A chop that simply stops at its last sample then clicks. The limit is -54.5 dB of Section 12.1, for sines of 40 and 55 Hz at 16 phases, with the start of the fade at the event (measured in simulation):

| Rise of the pitch | Stop at the last sample | Limited speed, as built |
| --- | --- | --- |
| None | -55.1 dB | -55.1 dB |
| 12 semitones in 20 ms | -55.5 dB | -55.5 dB |
| 12 semitones in 5 ms | -41.6 dB | -55.9 dB |
| 24 semitones in 20 ms, half of it before the fade | -53.6 dB | -54.1 dB |
| 24 semitones in 5 ms | -31.4 dB | -55.0 dB |
| Jump of 12 semitones | -31.9 dB | -54.8 dB |
| Jump of 24 semitones | -21.7 dB | -54.8 dB |

The remedy costs one division in each tick. In each tick, the speed rises at most to the rest of the chop divided by the frames that the fade still needs. It never falls for this reason. The end of a chop with a very fast rise therefore stays at a lower pitch for up to 256 frames (5.8 ms), while it fades out. These alternatives were rejected:

- A fade that skips a part of its curve when the end comes near, at an unlimited speed. In the comparison with the sound that goes on, a rise of 12 semitones in 5 ms gives -35 dB with it, and -53 dB with the limited speed.
- A fade that always allows for the largest speed of 4 would begin up to 1,024 samples before the end, and shorten each chop.

A falling pitch lengthens the rest of the chop, so the fade ends before the end is reached.

The fade needs 256 frames, so it lasts longer than a very short chop at a high speed. Such a chop fades from its first tick on, and its fade skips points of the curve. This is intended and no fault. A chop of the shortest length, 256 samples, sounds like this (measured in simulation, for a constant signal with the shortest attack):

| Speed | Length | Peak level | Sound |
| --- | --- | --- | --- |
| 1 | 5.8 ms | 0.92 | A short tick |
| 2 | 2.9 ms | 0.72 | A click |
| 4 | 1.5 ms | 0.36 | A quiet click |

A break at 22.05 kHz with its original pitch has a speed of 0.5, so its shortest chop lasts 11.6 ms.

#### 4.2.4. Cost

`just device-cost` estimates these cycles, by the calibrated value of Section 5.5 of `docs/design/benchmark.md`:

| Stage | Kernel `sampler`, first block | Kernel `sampler-tail`, block with a replaced chop | `load-track-breaks`, slowest block without its inserts |
| --- | --- | --- | --- |
| Modulation | 49,687 | 31,142 | 35,367 |
| Sampler | 47,959 | 75,216 | 55,427 |

The first tick of a new patch costs more modulation than any later one, but the block with a replaced chop is the slowest one. There, a chop replaces another one at the largest speed, whose tail lasts for the whole block, and its first sample lies 504 samples into a block of the format, which the decoder has to pass first. In the kernel `sampler`, the replaced chop ends within that block, so its sampler takes only 62,139. In the next block, the tail costs 27,444 beside the new chop. All 32 connections are used, and all parameters that a modulator can move change in each tick. The hand-made track plays 4 bits, and its decoder is cheaper for each frame. Its sampler takes about 20,000 cycles less than the replaced chop of the kernel, and the figures of the full load do not include this difference. The fastest block of the kernel `sampler` takes 62,050 cycles for both parts.

By the call graph of the image, the kernels use at most 2,060 bytes of stack, through the sequencer. The function that renders a block has a frame of 976 bytes.

#### 4.2.5. Waveforms

The screen shows a chop or a recording as a waveform. `Waveform` calculates it and draws nothing. The caller lends one `Column` for each pixel, which holds the lowest and the highest sample in 8 bits. The function works on CPU0 outside the audio path (proposal):

- `Waveform::new` takes the first sample, the end, and the columns. Each column stands for the same number of samples, or one more than another. The closest view has one sample for each column.
- `add_block` adds one block of the format, of at most 505 samples, and returns whether more follow. The main loop can do other work between two blocks. If the user moves the view, a new picture replaces an unfinished one.
- A column after the end of the recording stays empty.

Nothing is stored with the recordings. The kernel `waveform` estimates at most 38,399 cycles for a block, which are 0.12 ms at 320 MHz (calibrated value). This is a whole block that fills all columns of the 240 pixels of the screen. The next table follows from that figure (calculated):

| Picture | Blocks | Time |
| --- | --- | --- |
| One bar of about 1.6 s at 21.82 kHz | 70 | 8 ms |
| The 3 bars of the Amen, about 113,500 samples | 225 | 27 ms |
| 16 small pictures, each of the whole Amen | 3,600 | 430 ms |

The last row is the worst case for a grid of all chops, and real chops are far shorter. A picture of 56 columns takes 112 bytes, so 16 of them take 1,792 bytes. `add_block` uses about 1.1 KiB of the stack. The rejected alternative was an overview that is stored in flash, which would take space from the samples and would not serve the close views.

#### 4.2.6. Planned Time-Stretch

The parameter `Speed` is to get a third choice, an Akai-style time-stretch (OD-141). Its design is incomplete. Section 6 of `docs/design/roadmap.md` proposes its place in the order.

The stretch plays a break in short pieces, called cycles. The owner heard examples of it and liked the sound (OD-143). An agent then told the owner that the project would use the details below, and the owner has not objected. They are proposals:

- A cycle lasts 35 ms by default. The user sets this length from 15 to 80 ms, and modulators can move it. The sampler reads the value at the start of each cycle.
- One cycle fades into the next with a linear crossfade of 128 frames, which has no control of its own.
- Each chop starts a new cycle.

The examples had cycles of 672, 1,536, and 3,520 frames, which are about 15, 35, and 80 ms at 44.1 kHz (calculated). They computed the start of each cycle from the output time, so rounding errors did not add up. Their cycles ran through the whole loop without a restart at the chops, so the owner has not heard the third proposal.

During a crossfade, the stretch reads the break in two places, and a decoder passes up to 504 samples to reach its place (Section 4.2.1). Section 4.2.7 gives the estimated cost and the limits on the speed and the number of reads.

The design still has to settle these points:

- How a stretched chop ends, because nothing from its end on may be heard (Section 4.2.3).
- What the smallest and the largest stretch are.
- Whether `Pitch` stays independent of the tempo.
- What the stretch costs on the unit.

#### 4.2.7. Planned Sampler Engines

The owner wants four sampler engines and the features below, on the condition that everything fits (OD-144). By the estimate below, all of them fit beside the busy song if some chops get a lower speed limit. Nothing has run on the unit. Section 6 of `docs/design/roadmap.md` proposes the order.

| Sampler engine | What it does |
| --- | --- |
| Classic | Plays a chop as the sampler does now, with the choices `Keep pitch` and `Follow tempo` of `Speed` |
| Stretch | Plays a chop with the time-stretch of Section 4.2.6 |
| Freeze | Holds one place of the break as a grainy, sustained sound. A knob or a modulator moves the place. |
| Cycle | Repeats a tiny piece of the break so fast that it becomes a tone that can be played |

These features come with them:

- Reverse, for each chop.
- Loop, for each chop: off, forwards, or back and forth.
- Crunch, which lowers the sample rate without smoothing.
- A start that modulators and automation can move. The first version does not automate the chops (Section 4.2.2).
- Pitch, level, and pan for each chop.
- A keys mode, which plays one chop across the keyboard, with one voice at first.

A trial on 2026-12-25 ran code for the four engines and the six features in the emulator. That code is not merged. The rules that follow from it are proposals:

- A chop reads at most 2 samples for each output frame if it plays with Stretch or Freeze, in reverse, or in a loop. For the breaks at about 21.8 kHz, this is still about two octaves above the original pitch (calculated). A chop with Classic and neither reverse nor a loop keeps the limit of 4. Cycle has no limit of 2.
- A sounding chop has at most two reads, and two only during a crossfade. A replaced chop fades out and starts no new cycle, jump, or turn. A new chop starts with one read, and its first cycle lasts at least 640 frames. There are therefore never more than three reads at once.

The two tables below give the slowest block of the sampler track, and what is then left on CPU0 beside the busy song, in thousands of cycles. The sampler track is estimated with the calibrated value (Section 5.5 of `docs/design/benchmark.md`). Cache misses are not included.

"Left on CPU0" is calculated as 371 - 1.03 x (287.0 + sampler track - 75.9) - 14:

- 371 is the limit of CPU0, and 14 is the work of the other core.
- 287.0 is the busy song on CPU0 with the trial code. Without that code it takes 279.1 (both estimated), so part of the difference from the figure in Section 5.6 of `docs/design/benchmark.md` is the dearer reader of the trial.
- 75.9 is the sampler track with Classic.

The formula assumes that the slowest moments coincide, and that the sampler patch of the song costs about the same as the one of the trial.

The first table is for a usual patch. The movable start and the values for each chop were not timed alone.

| Sampler engine or feature | Sampler track | Left on CPU0 |
| --- | --- | --- |
| Classic | 75.9 | 61 |
| Stretch | 89.3 | 48 |
| Freeze | 90.3 | 47 |
| Cycle | 88.9 | 48 |
| Reverse | 83.4 | 54 |
| Loop | 75.7 | 61 |
| Crunch | 78.0 | 59 |
| Keys mode | 77.4 | 60 |

The dearest combinations show why the limit of 2 is needed:

| Combination | Samples for each frame | Sampler track | Left on CPU0 |
| --- | --- | --- | --- |
| Stretch, reverse, loop back and forth, Crunch, and keys mode | 2 | 129.1 | 6 |
| The same, at the highest pitch | Above 2 | 142.3 | -7 |
| Loop, reverse, and Crunch | 2 | 112.2 | 24 |
| The same | 4 | 148.3 | -13 |

The trial code did not have the limit of 2. The figures at 2 come from kernels that run at that speed. The hardest case of Cycle in the trial, with everything moving, Crunch, and the keys mode, took 118.9 (estimated) and leaves 17 (calculated). Cycle at the highest pitch was not tried.

If the unit has less room than the 6 that the first combination leaves, the limit can fall to 1, or the sampler can refuse reverse together with Stretch. In the slowest song nothing extra fits, and the present sampler does not fit there either.

The estimate of the emulator counts too little in a few cases. In these kernels, the trial found none of the affected operands or multiplications that read memory, and at most 2 interrupt returns. A correction should therefore leave the figures as they are (inferred). The cost of ordinary wide multiplications was not checked.

The trial also gave these sizes:

- The sampler takes 2,284 bytes of RAM. The drum kit is larger (Section 11), and each track has room for the largest instrument, so the RAM reserve does not shrink.
- Only Cycle needs decoded pieces of a recording, 2 of 514 bytes each. Reverse decodes short segments with the same reader as the other modes, so it needs no buffer for a whole block of the format.
- The code grows by 6.3 KiB.
- The sampler has 13 parameters in place of 6.

In the trial, one sampler engine applies to the whole track, because the parameters belong to the track. Direction, loop, pitch, level, and pan belong to each chop and need new fields in the stored chop (Section 5.4 of `docs/design/project-format.md`).

These points are open:

- Whether each chop can have a sampler engine of its own. An agent told the owner that it would prefer this if it fits.
- Whether the sampler engines are choices of `Speed` or a parameter of their own. OD-141 makes the stretch a third choice of `Speed`, while OD-144 lists it as a sampler engine.
- How the keys mode works with melodic note effects, which the sampler does not support (OD-33), and with note numbers above 15, which it drops at present (Section 4.2.2). The trial took note 60 as the original pitch.
- Whether the owner likes the sounds of Freeze, Cycle, Crunch, reverse, and loop, which they have not judged yet.

The owner named the sampler plugin Amigo as a reference. It has reverse, loops, slice modes, chromatic modes, an adjustable sample rate, and an Akai-style stretch [AMIGO] [AMIGO-CDM].

### 4.3. Drum Kit

The number of a note, from 0 to 7, selects the hit, and any other number is dropped. A hit applies its level and pan to what it plays, which is either a drum model (Sections 4.3.1 to 4.3.4) or the sum of two parts. One part is the tone of an `FmPair`. The other is a recording or noise, as the parameter `Sample` chooses, and never both (OD-63). To layer a recording and noise, the user plays two hits, which take two of the 4 sounding hits (OD-50).

The tone starts at phase 0 and at its highest pitch, which falls by `Sweep` semitones. What is left of the sweep falls by 60 dB in `Sweep time`, in one step per tick, and the `FmPair` moves to each new pitch over the tick. The parameter `Feedback` sets the feedback of the `FmPair` (OD-63). It acts on the modulator, so it is heard only while `FM index` is above 0.

Each part has a decay envelope of its own: `Decay` shapes the tone, and `Smp decay` the recording or the noise (OD-63). The rest of this section is a proposal, except where it cites an owner decision.

A hit ignores the end of its note and ends when both parts have ended, or earlier by the rule below. Otherwise the length of a step would cut off cymbals, and Section 7.3 of `docs/design/sequencer.md` calls a drum hit short. The kit still passes the note end to `vave-mod`, so modulation envelopes are released.

- With `Sample` at `Off`, a missing recording, or a `RecordingError`, the envelope of that part counts as ended, so the hit ends with `Decay`.
- A recording that has played to its end counts as ended too, whatever `Smp decay` says. The decoders tell this with `has_played`.
- A hit also ends when its loudness has fallen below -80 dBFS, so that nobody hears it and it no longer takes a voice and computing time. The rule counts the level of the note and the levels of both parts, `Tone level` and `Smp level`, because these two shape the sound, and a part at 0 is worth the saving. If a connection or an automation lane moves one of these two, the rule does not apply, because the level can rise again. The kit looks only at whether such a connection or lane exists, and not at its amount.
  - `Level` does not count. Whoever pulls it to 0 for a moment and up again expects the ringing cymbal to be there still. A hit with `Level` at 0 therefore keeps its voice until its sound has died away.
  - `Balance` of a snare model does not count either. The rule takes the sine that has fallen less at its full share, because the other one can hide it until a hand or a modulator turns `Balance` back.
  - Limits: a distortion insert after the kit can raise a cut tail by up to 36 dB, to -44 dBFS, and a rise of `Drive` raises a quiet sine by up to 22 dB (both calculated).
- What is left at the end goes on in the ring-down (Section 5.6), so the filters do not stop with a step. In the last 64 frames before the end, the presets reach at most -75 dBFS in each channel, with the rim shot of the 909 and the closed hi-hat, and the open hi-hat of the 808 -62 dBFS, because its machine cuts it off there (measured in simulation, with notes at full level).
- For the choice of a voice (Section 5.1), the loudness of a hit adds both parts, each as the value of its envelope times all its gains, also `Level`.

Noise comes from a pseudo-random generator and a band-pass filter, in the kernel `noise` of `vave-dsp`. `Smp level` sets its level and `Smp pitch` its brightness (OD-63). The owner listened to noise at -32, -16, 0, 16, and 32 semitones on 2026-12-23 and confirmed the range of the brightness around 3,000 Hz: "brightness range is good". The other details are proposals, also the Q and the level, about which the owner said nothing:

- The centre of the filter is 3,000 Hz x 2^(p / 12), where p is `Smp pitch` plus `Pitch`, limited to -32 to 32 semitones. It reaches from 472 to 19,049 Hz (calculated), and 3,000 Hz is a round value that keeps the upper end below the 20 kHz limit of `Cutoff`. The speed of a recording changes by the same interval.
- The filter is `Filter` with the output `Band` and a Q of 0.7. A band-pass filter also removes the DC offset. A low-pass filter was rejected, because bright noise for a hi-hat would keep all its low frequencies.
- A narrow band at a low centre holds less energy, so the kernel adjusts its gain to keep the level constant. The target is -12 dBFS (root mean square), of which the peaks need all 12 dB and up to 3 dB more (measured below).
- The noise differs each time the hit plays. Its seed is the `hash` of `vave-mod` over the seed of the track's `Patch`, a constant for the purpose, and the count of the note. While the seed of the project is frozen (OD-40), a clip therefore sounds the same after each start of playback.
- `Sample` offers one kind of noise. An earlier proposal had a second one, which repeated the same samples in each hit. The owner compared both on snares and closed hi-hats on 2026-12-23: "i can't hear a difference between the changing vs identical noise". An agent, and not the owner, concluded that the repeated kind goes. The changing one stays, because two hits with the same noise that play together add up like one louder sound. A second kind can still join the end of the list later.

The kernel takes the seed and the sum p. Its generator is linear congruential: each word is the last one x 1,664,525 + 1,013,904,223, modulo 2^32. The two numbers come from Section 7.1 of [NUMREC], which names Knuth for the first and H. W. Lewis for the second. They meet the conditions for the full period of 2^32 [LCG-WIKI]. This project also ran through the whole period on the host, which lasts 27 hours of sound (calculated).

An xorshift generator was rejected. Its spectrum was equally flat in a test on the host, but it needs about 2 cycles more per frame (calibrated estimate) and cannot start at 0. The first words of nearby seeds would be alike, so the kernel mixes the bits of the seed first, and each seed keeps a start of its own. The mixing has the steps of the 32-bit finalizer of MurmurHash3, which its author placed in the public domain [MURMUR].

Measurements on the host show these limits of the proposed values:

- Level: over 45 s, the root mean square is within 0.03 dB of the target from -32 to 32 semitones. Short bursts differ from seed to seed. At -32 semitones, 98% of the bursts of 50 ms lie within 1.1 dB, and those of 5 ms from -3.5 to 2.6 dB.
- Peaks at a constant brightness, over 200 seeds of 10 s: 2.2 dBFS at -32 semitones, 1.6 at -16, 0.3 at 0, and 0.2 at 32.
- Loudness: with the A-weighting, which follows the ear, the level is -11.4 dB at -8 semitones and -18.7 dB at 32. The brightest noise therefore sounds softer than its level.

A jump of the brightness takes one tick. Large jumps downwards raise the level above the target, and jumps upwards do not raise it by more than 0.2 dB and lower it by up to 2.5 dB. The table shows the loudest single frame after a jump, as a mean over 20,000 seeds:

| Jump in semitones | Above the target |
| --- | --- |
| 32 to -32 | 5.7 dB, 24 frames after the jump. The level is more than 1 dB above the target until frame 60, which is 1.4 ms. |
| 32 to -12, 32 to 0 | 5.2 dB, 4.6 dB |
| 24 to -24 | 1.5 dB |
| 12 to -12 | 0.4 dB |

The kernel calculates the gain for each group of 8 frames from the centre that the filter has there. A gain on a straight line between both ends was rejected, because the right gain has a minimum in between. It gave 13.8 dB for the first jump and peaks of 10.3 dBFS. What is left comes from the sound that the filter already holds.

One hit therefore needs headroom above 0 dBFS. A square LFO from one end to the other, at any rate up to one change per tick, gave peaks of up to 2.8 dBFS. Four noise hits that sound together have a level of -6 dBFS before their envelopes (calculated). The engine uses `f32`, so nothing clips before the safety limiter, but the limiter acts on a single noise hit when all levels are at 0 dB. Presets of the kit leave room with `Level` or `Smp level`.

By the calibrated estimate (Section 5.5 of `docs/design/benchmark.md`), the noise of one hit takes 6,700 cycles per block at `opt-level = "s"`, or 52 per frame, when it is rendered in ticks of 32 frames. If the brightness changes in every tick, it takes 12,200. The start of a hit adds 700. At level 3, these figures are 6,100, 10,200, and 400. These estimates leave out the envelope, the level, and the tone, and nobody has timed the kernel on a unit.

A clap needs several bursts in a row, which one decay cannot give. The clap models of Section 4.3.1 have them.

`Choke` puts a hit into one of 4 groups or into none. OD-63 decides on the choke, and the groups are a proposal. A hit that starts ends every other sounding hit of its group in the same kit, so a closed hi-hat ends an open one, and an open one ends a closed one. The rejected alternative was a parameter that names the hit to end. It names only one, so a closed hi-hat could not end both an open and a pedal hi-hat.

- A choked hit ends in the ring-down like a replaced one (Section 5.6), so it needs no further memory, and no hit is too young to be choked.
- A voice keeps the group that it read in the first tick of its note. If two hits of a group start in the same tick, the later one in the order of the events stays. The other never sounds and counts as a dropped note.
- The kit chooses the voice of a new note first (Section 4.1) and reads `Choke` afterwards, so that a lane can set it. If all 4 voices sound, the new hit can therefore replace a hit outside its group and also choke one inside it.
- A dropped note chokes nothing. A repeat of the same hit follows Section 5.1, with or without a group.
- The kit calls `end_voice` for choked hits in `finish_tick`.

#### 4.3.1. Drum Models

The owner asked on 2026-12-24 whether the kit could use "several different synthesis engines for different drum hits", heard the result, and accepted it (OD-93). The models, their split into kernels, and all details below are proposals.

The module `drums` of `vave-dsp` has four kernels. Each follows the circuit of a group of sounds, and a `Kind` selects the constants of one sound or machine:

| Kernel | Kinds | How it works |
| --- | --- | --- |
| `Kick` | Bass drum and toms of the 808, bass drum of the 909 | One sine whose pitch falls in a fast and a slow part, a soft clip that keeps the peak, and a click from a decaying pulse and filtered noise |
| `Snare` | Snare, rim shot, and claves of the 808, and snare, toms, and rim shot of the 909 | Two sines at a ratio, a soft clip, and noise through a band-pass and a high-pass filter |
| `Metal` | Closed hi-hat, open hi-hat, cymbal, and cowbell of the 808 | Six square waves, or two for the cowbell, through one or two band-pass filters with decays of their own, an amplifier that favours one side of the wave, and a high-pass filter |
| `Clap` | Clap of the 808 and of the 909 | Four bursts of noise and a tail through a band-pass and a high-pass filter |

"808" and "909" stand for the Roland TR-808 and TR-909. The project wrote the models from published descriptions of the circuits [TR-808] [TR-909] [WERNER-BD] [WERNER-CY] and fitted the constants and settings to recordings of the machines. It copied no code, and no recording is in the repository or in the models.

- A model works in segments of 32 frames from its own start. Settings that `set` passes apply from the next segment, in which levels, filters, and the pitch of `Kick` move in a straight line. The pitch of `Snare` moves in one step per segment.
- The pitch of `Snare` has already fallen for one segment when the first one sounds, so a sweep starts below the interval that `Sweep` sets.
- `level` gives about the largest level that the next samples can reach, with the click of `Kick` and the noise. It serves the choice of a voice.
- `is_finished` tells that the decays have ended, at -80 dB or where the amplifier of the machine cuts them off. It does not look at the levels of the settings, so a hit goes on when a modulator holds its level at 0 for a while. The tail of `Clap` is the exception: at a level of 0 it counts as ended, so that it does not hold a voice in silence. A modulator that holds `Tail level` at 0 when the last burst is over therefore ends the clap.
- The last burst of `Clap` decays 5.92 times as slowly as the others in the 808 and 5.09 times in the 909, by the fits. `Bst decay` therefore ends at 0.5 s, so the last burst is over after at most 4 s (calculated). The presets use up to 0.02 s.
- With decays near 0, the filters after the amplifier can still ring when a hit is finished, so its end can click if the caller cuts it off there. A reviewer of this project measured up to -33.5 dB, with the rim shot of the 808. `Snare` now waits until its offset has fallen below -80 dB, and the kit ends every hit in the ring-down of Section 5.6 (proposal).
- Peaks go above full scale: a closed hi-hat reaches up to 8.5 dBFS (measured in the review of the models), so loud settings need headroom before the limiter.
- The kernels do not oversample. At full `Drive`, the aliases of a bass drum with a sine of 2 kHz are at -23 dB (measured in the same review).
- `drums::presets` holds 27 fitted sounds, 17 of the 808 and 10 of the 909, as constants with names of at most 12 characters. They become presets of the kit.
- The hi-hats and cymbals of the 909 are recordings in the machine itself [TR-909], so the kit plays them as recordings, which the owner found good: "cymbal samples for the 909 sounds good".

The 808 clap, closed hi-hat, and cymbal are the models that lie furthest from the originals. The owner was asked whether these three should be recordings, and answered: "The new 808 and 909s sound very good". An agent, and not the owner, reads this as consent to synthesize all three.

#### 4.3.2. Choice of a Model

A model is an entry of `Sample`, after `Noise`. A hit with a model plays the model alone. Its FM tone, recording, and noise are silent, and to layer them the user plays two hits. A separate parameter for the type of a hit was rejected, because no hit has a free number (Section 7.2), and because `Sample` already excludes noise and recordings from each other.

The hit reads `Sample` in the first tick of its note, as before, so a lane can give each step another model.

- Values: the settings of a model use the numbers of the hit that the tone and the recording would use. Section 7.2 gives their names and curves for each model. A number stores a value from 0 to 1, which every curve accepts, so each value stays valid for each model.
- Choice by hand: when the user selects a model entry, or goes from one to another kind of entry, the firmware also sets the numbers of the hit to the defaults of the new entry. A step from one recording to another changes only `Sample`. These are at most 12 changes, and a block takes 32 (Section 9). Without this, a decay or a level of the old sound would set some other property of the new one.
- Choice by a lane or a stored value: nothing else changes. A lane that switches between entries therefore suits entries with the same table, such as the bass drums of both machines.
- Modulation: a connection stays on its number and moves the value from 0 to 1, whatever the number means. After a change of the model, it can move another property. The interface shows the present name, and it does not remove the connection.
- Lanes: a lane also stays on its number and keeps its values.
- Sounding hits: a hit that sounds keeps its model. While `Sample` names another entry than the one that it started with, it reads no new settings, because they belong to the other table. Its envelopes and the sweep of its tone go on with the last ones.

`Tone level`, `Tone freq`, `Sweep`, `Sweep time`, and `Decay` keep number, curve, and range between the FM tone, `Kick`, and `Snare`, so modulation of these goes on with the same meaning.

`Pitch` and the fine offset of a note (Section 13.1) shift the frequency of `Kick` and `Snare` and their click or noise. In `Metal` and `Clap`, they shift the filters, because the square waves have a fixed pitch.

#### 4.3.3. Shared Oscillators

In the 808, the hi-hats, the cymbal, and the cowbell share six oscillators that never stop [WERNER-CY]. The kit does the same (proposal). It renders `Oscillators` once per tick, and only while a voice plays `Metal`.

Six kernels `Oscillator` would take about 30 thousand cycles per block (estimated from the synthesizer in Section 5.5 of `docs/design/benchmark.md`), and the loops take 8.3 thousand. `Loops` holds the six waves as three loops of two waves each, of 1,660, 637, and 1,399 frames of 16 bits. The loops have different lengths, so their sum repeats only after hours (calculated). `Loops::new` computes them once at the start of the firmware, into memory that the caller lends, with integer phases, so the host and the unit get the same bits.

- The loops take 7,392 bytes of RAM, once for both kits. The firmware lends the memory, as for the lines of the delay and the reverb, and the engine passes the loops to each kit. They come from the reserve of Section 7.1 of `docs/design/architecture.md`.
- Flash would save the RAM, but a block reads 768 bytes of the loops, and the 12 to 15 cache lines would cost 6 to 11 thousand cycles if none is cached (calculated from Section 5.5 of `docs/design/benchmark.md`).
- Metal hits that overlap share one place in the waves, as in the machine. When a hit starts while no other metal hit sounds, the kit creates `Oscillators` anew from the seed that noise would get (Section 4.3), so repeated hits differ and a clip still sounds the same after each start of playback. The exception is a cymbal that still rings when playback starts: the oscillators go on, and the first metal hits of the clip differ from those of the last start.
- The rate of the loops is the full 44.1 kHz. At half the rate, the hi-hats and the cymbal would lose what lies above 11 kHz, which holds between a tenth and a half of the energy of the originals (measured by this project on recordings).

With the shared loops, a hi-hat costs about as much as a snare, and a cymbal or a cowbell about 10 thousand cycles per block more. Section 4.3.5 holds the cost of each kind of hit.

#### 4.3.4. Models and the Voice Rules

- Loudness for the choice of a voice (Section 5.1): `level` of the model times the gains of the hit. A clap counts at the level of a burst until its last burst has started, so that a soft gap between two bursts does not make it the quietest hit.
- End of a hit: a hit with a model ends when `is_finished` is true, or below -80 dBFS as any other hit (Section 4.3).
- Choke: `Choke` acts as for any other hit. The closed and the open hi-hat of the 808 choke each other when both are in one group.
- Replaced hits: a model renders the ticks into the same two buffers, before the gain, so the ring-down needs nothing new. Section 5.6 gives its measurements.

#### 4.3.5. Cost of the Hits

All 4 sounding hits of a kit may be of any kind (OD-50), and an ordinary beat has to fit without the end of a hit. Under overload, the voices that were triggered least recently end first (OD-94, OD-95). This project concludes from it that a kit needs no limit of its own, and that the budget of Section 10.1 decides when a hit has to end (proposal). The kit supplies three functions for the budget:

- `end_hit` ends the hit of one voice, which a plan names (Section 10.1). The hit goes on in the ring-down of the kit, like a replaced one (Section 5.1). The function lowers no limit, so the next note can start a hit again. It does nothing for a free voice.
- `sounding_hits` describes each sounding hit with its number, its age, the kind on which its cost depends, and its choke group. The kind and the group are those with which the hit started, but a hit whose recording is over counts as a tone alone.
- `is_ringing_down` tells whether hits that ended early still ring down.

A track reads both reports before each block, so they only copy what the kit holds. With the choke group, it can tell which hits a new one ends. `end_oldest_hit` ends the hit that started first. A plan does not use it, because it can keep an older hit that a new one replaces anyway.

The first six columns say what a single hit adds to a kit in a block of 128 frames, in thousands of cycles. A trial kernel, which the repository does not hold, ran in the emulator with 8 settings per hit that move in each tick. The values are calibrated (Section 5.5 of `docs/design/benchmark.md`). "Starts" includes `note_on`. "Replaces" is the block in which the hit starts in place of the same hit, which ends in the ring-down. The last two columns are a quarter of what four equal hits add. "At 3" is the profile of the firmware, with `vave-dsp`, `vave-mod`, and `vave-engine` at `opt-level = 3`:

| Hit | Starts, at `"s"` | Sounds, at `"s"` | Replaces, at `"s"` | Starts, at 3 | Sounds, at 3 | Replaces, at 3 | One of four that sound, at 3 | One of four that replace, at 3 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Tone alone | 36 | 32 | 44 | 28 | 27 | 34 | 30 | 33 |
| Recording of 3 bits and tone | 46 | 41 | 50 | 36 | 35 | 39 | 37 | 40 |
| Recording of 4 bits and tone | 43 | 38 | 47 | 34 | 33 | 37 | 35 | 38 |
| Noise and tone | 46 | 43 | 51 | 36 | 36 | 39 | 38 | 40 |
| 808 bass drum, 808 tom | 33 | 28 | 40 | 26 | 23 | 32 | 26 | 32 |
| 909 bass drum | 33 | 28 | 37 | 26 | 23 | 29 | 26 | 32 |
| 909 tom, both snares, rim shot, claves | 37 | 32 | 41 | 29 | 26 | 32 | 30 | 34 |
| Hi-hats | 52 | 46 | 56 | 30 | 28 | 32 | 27 | 29 |
| Cymbal, cowbell | 61 | 57 | 65 | 40 | 39 | 43 | 39 | 40 |
| Claps | 31 | 26 | 35 | 22 | 20 | 25 | 24 | 27 |

- A kit in which nothing sounds takes 10 at `"s"` and 6 at 3. The modulation of its track is not in the table.
- With four hits, each one costs more than a single one: 14% more for a snare or a bass drum, 20% for a clap, 9% for a tone alone, and 6% for a recording or noise, but 1 to 5% less for a hit of `Metal`. The first hit writes its sound where an empty kit writes silence, which saves about 5 at 3. Each further hit pays its full cost, about 31 for a snare. The plan of Section 10.1 therefore uses the figures of four hits.
- A single hit of `Metal` includes the shared oscillators, which take about 19 at `"s"` and 6 at 3, with the clearing of their buffers. A second such hit does not pay them again.
- A hit that ends frees what it costs while it sounds. The first block of its ring-down takes back 2, or 5 if the hit has a low part (Section 5.6), whether it dies away, is replaced, or is ended by `end_hit` or `end_oldest_hit`.
- Because a silent hit ends (Section 4.3), a hit of a short recording with a long `Smp decay` no longer costs this for seconds.

Two rules keep these costs down without a change of any sample:

- A hit converts a setting for its kernel only when the value has changed. The speed of a recording also follows a new recording with another sample rate under the same entry. A setting that moves in every tick is still converted in every tick.
- A part without a level is not computed. This holds for the second sine of a snare model, for every noise, and for the bands of `Metal`. The generator of a skipped noise still moves on, so the noise that follows is the same.

Three shorter forms change the sound a little. An agent, and not the owner, chose them on 2026-12-24 without a listening test, because the differences are far below what anyone can hear, by the figures below. "Error" is the energy of the difference between the old and the new sound, relative to the sound itself. It is the worst case of the 16 models, the tone, the noise, and a recording, at their default values and with 8 settings that move by small LFOs (measured on the host with the kit that has all three). The savings are in thousands of cycles at 3, for the kernels `kit-models` and `kit-recordings`, from a trial of each form:

| Form | Error | Saves with the dearest models | Saves with recordings and tones |
| --- | --- | --- | --- |
| The sines of the snare models come from the last sample, with a new start in each tick (`SteadySine`) | -95 dB with the claves and the 808 rim shot, and -106 dB or less with the others | 15 | 0 |
| The filters of `Metal` and of the noise of `Snare` compute one output only (`BandPass` and `HighPass`) | -72 dB with the cowbell, and -105 dB or less with the others | 7 | 0 |
| The sines of the FM pair use a polynomial of degree 5 instead of 7 | -83 dB | 0 | 5 |

These figures are inaudible beside the hit itself, so all three forms stay. Some settings give a larger difference than the default values:

- With settings that move strongly, a tone, a recording, and noise differ by up to -80 to -81 dB (measured on the host).
- `BandPass` and `HighPass` differ more at a low cutoff, because their coefficients are rounded (measured on the host, the first row with noise and the others in the review of this change):

  | Sound | Difference |
  | --- | --- |
  | Cowbell with `Tone` four octaves lower, at 55 Hz | -41 dB |
  | Closed hi-hat with `Tone` 60 semitones lower | -58 to -61 dB |
  | Cowbell with `Low cut` 24 semitones lower | -70 dB at rest, and -58 dB with an LFO of 3 semitones on `Low cut` |
  | Cowbell with small LFOs | -72 dB, and -74 dB with one on `Low cut` alone |
  | Cymbal at its default values | -105.5 dB |

- The rounding also moves the pole of such a filter. The pole lies up to 24 cents beside its place between 20 and 30 Hz, up to 11 between 30 and 60 Hz, up to 3 between 60 and 240 Hz, and at most 0.2 above (calculated for a Q from 0.7 to 40). This shifts the place of a filter and not the pitch of a drum.
- The FM pair differs by up to -60 dB at an index of 10 and a feedback of 1 (measured on the host), because the modulation multiplies the error. Section 3.2 of `docs/design/benchmark.md` gives its errors.

The dearest four models now take 150 at 3 in place of 170, and four recordings of 3 bits with tones 165 in place of 170. The recordings are therefore the dearest hits (Section 5.5 of `docs/design/benchmark.md`). Two more changes are proposals, and the code contains neither. The error of the second one would have to be heard first, and the unit has not measured yet how much time is left:

| Proposal | Error | Saves with the dearest models | Saves with recordings and tones |
| --- | --- | --- | --- |
| 1. Moving filters get new coefficients every 16 frames instead of 8 | -52 dB, and none at rest | 4 | 0 |
| 2. Each hit reads its settings in every second tick | -19 dB, and none at rest | 9 | 9 |

The error of proposal 2 comes mostly from small shifts in time, because a moving pitch arrives up to 0.7 ms later. The level of a third of an octave changes by 0.06 dB on average and by 1.4 dB at most. With both proposals, the dearest models would take about 137 and the recordings about 156 (calculated).

Three proposals for a lower cost were rejected:

- A weight for each hit. A hit with `Snare` or `Metal` would weigh 3, any other hit 2, and the sounding hits of a kit at most 8 together. This ends hits also when the rest of the engine leaves enough time, and it narrows OD-50. At the costs of that time it would also not have been enough, because a cymbal, a snare, and a bass drum that start together cost more than the 4 hand-made hits of the loads.
- The preparation of a hit in the blocks before it starts. A start costs at most 5 more at 3 than a block in which the hit sounds, and at most 1 more for the dearest hits, so this would save little, and live notes are not known in advance.
- Half the rate for the filters of the models. It halves only what moving settings add, which is 5 of 23 thousand cycles of the kernel for a snare and 12 of 27 for a cymbal at `"s"` (calculated).

### 4.4. Virtual Analogue Synthesizer

A voice adds two oscillators, each a saw or a pulse, filters the sum, and multiplies it by the amplitude envelope. The voice ends when the envelope has reached 0. With the envelope ahead of the filter, a high resonance would ring on after the note and occupy the voice for seconds.

The pitch of each oscillator is the pitch of the note after tuning and glide, plus the parameter `Pitch`, plus the interval of the second oscillator. The frequency is 440 x 2^((p - 69) / 12) Hz, limited to the range of `Frequency`.

A synthesizer track has 1 to 4 voices, set by the parameter `Voices`. With 1 voice, the track is monophonic. The maximum of 4 is a proposal. It fits the owner's theme of four of each thing (OD-54), is the proposed answer to question 4 in Section 10 of `docs/design/architecture.md`, and matches the full load of the benchmark.

The module `synthesizer` follows these rules, which are proposals:

- A change of `Filter` during a note fades from one output of the filter to the other over the 256 frames of `Crossfade`. The kernel of the filter calculates all three outputs from one state, so the voice needs no second filter. Another change waits until the fade is over. This costs about 21,500 cycles more in a block in which 4 voices fade, and up to 1,500 in every other block (estimated with `just device-cost`). Two cheaper ways were rejected. A change with the next note leaves a held note as it was while the user turns the knob, and it clicks when the note takes over a sounding voice, because the filter keeps its state. A dip of the level to 0 and back takes 512 frames and is heard as a gap.
- `Mix` is the share m of the second oscillator, in a sum of (1 - m) and m. It moves in a straight line over a tick.
- A voice that is taken over keeps all its old parameters up to the exact frame of the new note. The new values begin there, except for the place between left and right. The voice moves to it over 256 frames.
- With `Retrigger` off, the envelope goes on only if the glide says `PreviousNote::Connected` and the voice is still held. An old note that ends on the frame of the new one counts as held. In all other cases, the envelope starts its attack from the present level.
- `Glide curve` and `Glide when` are read at the start of a note, so a change of them never moves a pitch that sounds.
- A voice that is too many ends in the shortest release, whatever `Release` says, and its modulators are released too. The end of its note does not change this. `limit_voices` with 0 allows no voice.
- A pulse is constant between two steps. For low notes, what a high-pass or band-pass filter leaves of it falls through the subnormal numbers, which reach the output. They cost nothing extra on an FM-1 (Section 2.1 of `docs/research/hardware.md`), so nothing removes them.
- A voice ends with its envelope, also when it decays to a sustain level of 0 while the key is held.

`just device-cost` estimates its slowest block, by the calibrated value of Section 5.5 of `docs/design/benchmark.md`:

| 4 voices, slowest block | Kernel `synthesizer` | `load-track-synthesizer`, without its inserts |
| --- | --- | --- |
| Modulation | 56,865 | 51,152 |
| Synthesizer | 116,096 | 62,394 |

The slowest block of the kernel is the one in which 4 new notes take over all voices, and no other block needs more for either stage. The kernel first renders a block that it does not report, because the first tick of a new patch costs more modulation than any later one. The kernel does more than the load on purpose. All 32 connections are used, and each parameter that a modulator can move changes in each tick, so every gain, the mix, and the envelope settings move. The load has no amplitude envelope, no glide, no mix, and no gains for the level and the pan of a note. The full load therefore counts too little for a synthesizer until step 17 replaces its hand-made tracks (inferred). The fastest block of the kernel takes 149,209 cycles for both parts. The kernel `synthesizer-unison`, which plays one note on all voices, takes 50,400 and 115,151 in its slowest block.

The kernel `synthesizer-plain` plays the same chords with a usual patch, in which an envelope for each voice opens the filter and an LFO moves the width of the pulse. Its slowest block takes 34,535 cycles for the modulation and 97,440 for the synthesizer. The frequency of an oscillator and the coefficient of a filter are calculated only when the pitch or the cutoff has changed. This saves about 1,800 cycles in that block, and costs about 150 where everything moves. Reading the parameters that no voice modulates only once for all voices was rejected. It saved less than 50 cycles there and cost 2,400 in the slowest block of the kernel `synthesizer`.

By the call graph of the image, the kernels use at most 1,944 bytes of stack, through the sequencer. The function that renders a block has a frame of 920 bytes.

#### Unison

With `Unison` on, one note plays all voices that `Voices` allows, detuned against each other and spread over the stereo field. With 4 voices, a note has 8 saws, and the track plays one note at a time. The whole section is a proposal, and the module implements it.

- Voices: `note_on` starts the note on one voice after another, by the table of Section 5.1. While the old note sounds, the new one takes over its voices in the order in which they started, so each voice keeps its place in the note. `Voices` needs no change.
- Note ends: `note_off` releases all voices that hold the note.
- Limits: `limit_voices` and a lower `Voices` remove the oldest voices of the note first. The rest keep their places, and the note loses power until the next one starts. A second note in the same tick is dropped, and counts as one lost note.
- Glide and `Retrigger`: each voice glides by itself with the same times, so the distances stay the same.
- Modulation: all voices get the same note values and start their modulators in the same tick, so a modulator for each voice moves the note as a whole.
- Detuning: voice k of n lies at `Detune` x (2k / (n - 1) - 1) from the pitch of the note, with k from 0. `Detune` is therefore the distance of the outer voices. `Spread` places the voices in the same way around the pan, so the lowest one is on the left.
- Start phases: a table gives each voice a start phase for both of its oscillators, with one row for each number of voices. If all voices started at 0, the note would begin with a peak as high as the sum of all saws. If they started at even distances, the fundamental would cancel until the detuning has moved the voices apart. The rows for 2 and 3 voices come from a search for the most even power of the fundamental and of the whole sound in the first 100 ms. The phases are the same for each note that starts on silence. A takeover keeps the phases that it finds, so the start of a note that follows without a rest can still be louder or quieter.
- Takeover: a voice can get another place in the note, for example after `Voices` or the voice limit has changed. Its pan then moves by up to the whole width. Over one tick, that clicked at -40 to -22 dB (measured). Over 256 frames along a smooth curve, it stays below the limit of a release in Section 12.1. All parts together, this raised the synthesizer by about 1,200 cycles in the slowest block. The same holds for the pan of a note without unison.
- Level: each voice has the gain 1 / sqrt(n). A note that starts on silence with 2 to 4 voices has the power of one voice to within 1.6 dB, and its fundamental to within 2.4 dB. This holds for the first 100 ms and for the first 2 s, with `Mix` at 0 and at 0.5, and with `Detune` from 0.05 to 0.3 (measured in the host tests). The peaks still grow, because the saws meet in phase from time to time.

A note with 4 voices costs what a chord of 4 notes costs. A chord of supersaws would need more saws in each voice. By the calibrated estimate, one saw takes about 610 cycles per voice and tick, and its frequency about 120 more. With 4 voices, each further saw per voice then costs about 11,700 cycles per block, and 7 saws in place of 2 cost about 58,000 (calculated). That is 6% of a block of one core at 320 MHz and adds 45% to the cycles of the synthesizer. The state grows by 16 bytes for each saw. This form is not built, because the full load leaves almost no room for it.

#### Desired Patches

The owner wants five patches (2026-12-24). They are patches of this engine and not engines: "Supersaw isn't an engine per se, just a desired patch". On the other four, the owner said "All 4 of those are definitely desired." The owner then heard examples of these patches, a bass line, and a chord sweep, and said: "Synth sounds seem like a pretty good start. Definitely acceptibke for a first iteration" (2026-12-24, spelling as written). The values below therefore stay as they are for now. A parameter that a row leaves out matters little, and "envelope" and "LFO" are modulators for each voice.

| Patch | Oscillators and filter | Amplitude and notes | Connections | Inserts |
| --- | --- | --- | --- | --- |
| Supersaw | Two saws, `Interval` 0.11, `Cutoff` 5,200 Hz, `Resonance` 0.8 | `Unison` on with 4 voices, `Detune` 0.16, `Spread` 0.85, `Release` 0.28 s | Envelope with 0.3 s of decay to `Cutoff`, 0.12 | None |
| Reese bass | Two saws, `Interval` 0.4, `Cutoff` 420 Hz, `Resonance` 1.8 | 1 voice, `Retrigger` off, `Sustain` 1, `Glide time` 70 ms, `Connected` | LFO at 0.3 Hz that never restarts to `Cutoff`, 0.14 | Distortion, 9 dB |
| Acid line | One saw, `Mix` 0, `Cutoff` 110 to 660 Hz by hand, `Resonance` 14 | 1 voice, `Retrigger` off, `Decay` 1.2 s to 0, `Glide time` 60 ms, `Settling`, `Connected` | Envelope with 0.25 s of decay to `Cutoff`, 0.26. Note level to `Cutoff`, 0.16, and to `Resonance`, 0.1 | Distortion, 15 dB |
| Hoover | Saw, and a pulse at `Interval` -12, `Cutoff` 3,800 Hz | `Unison` on with 4 voices, `Detune` 0.25, `Spread` 0.7, `Glide time` 80 ms | Envelope with 0.16 s of decay to `Pitch`, 0.11, which is 7 semitones. LFO at 4.5 Hz to `Osc 2 width`, 0.4 | None |
| Plucks | Saw and pulse, `Interval` 0.06, `Cutoff` 220 Hz, `Resonance` 2 | 4 voices, `Attack` 1 ms, `Decay` 0.45 s to 0 | Envelope with 0.16 s of decay to `Cutoff`, 0.45. Note level to `Cutoff`, 0.06 | None |

What was checked:

- The finest step of `Interval` is 48 / 32,768 semitones, or 0.15 cents, and its range is 24 semitones each way (calculated). Two saws of 55 Hz that lie one step apart beat once in about 215 s, so the steps are fine enough for a Reese bass.
- Overlapping notes slide already. `vave-seq` marks a note as `Connected` if the earlier one still sounds or ends in the same frame, so a step that lasts longer than its place in the clip makes a slide. The legato that `vave-seq` lacks concerns the launch of clips. No setting of a step says "slide", so the length has to say it.
- The filter has no self-oscillation, because it is linear and `Resonance` ends at 40. At 14, it rings clearly.
- The control tick does not blunt a pluck. A new voice reads its parameters for the end of its first tick and has them from its first sample, so the filter starts open. By then, an envelope with 0.16 s of decay has lost at most 0.5% of its way (calculated). The amplitude envelope moves with each sample, and its attack is at least 1 ms.

What is missing, ordered by the number of patches that it blocks:

| Missing part | Patches | Smallest change |
| --- | --- | --- |
| Sub oscillator beside a saw and a pulse | 1: hoover. A Reese bass gains from it too. | The proposal below. Until then, the second oscillator is both the pulse and the sub. |
| Chorus | 1: hoover | An insert with a delay line (candidate, see below) |
| Chords in unison | 1: supersaw | More saws in each voice, as above |
| Filter that drives itself and oscillates | 1: acid line | The acid filter of the roadmap |
| Setting for a slide | 1: acid line, for convenience only | A key of the step editor that sets the length of the note |

Every part that the Reese bass, the plucks, and the lead form of the supersaw need exists.

These parts stay open proposals, and none of them is built:

- Sub oscillator: a parameter `Sub level` with the number 24, and a third oscillator per voice, one octave below the first. It costs about 15,000 cycles per block with 4 voices (calculated). The full load leaves no cycles for it at `"s"` (Section 5.5 of `docs/design/benchmark.md`), so the measurement at 320 MHz comes first. The owner wants the hoover, but has not decided how it gets its sub.
- Chorus: an insert that reads a delay line at a time that an LFO moves. The line needs the 3,072 bytes that Section 11 reserves for a slot, which hold 17 ms of stereo sound. The cycles are calculated and not measured. A read with interpolation at a changing place costs about as much as a voice of the 4-bit decoder at its lowest speed, or 52 cycles per frame. With one read for each channel, and about 36 cycles for the writes and the mix, a chorus takes about 18,000 cycles per block. With two reads for each channel, it takes about 31,000. Both are more than the 14,300 of a distortion.
- Chords in unison, the acid filter, and a slide setting for a step, as the table describes them.

### 4.5. Values of a Note

| Value | Use in the engine | Marked in the descriptor |
| --- | --- | --- |
| Level v, from 0 to 1 | A gain factor of v^2, so half the level is 12 dB quieter (calculated) | No |
| Pan, from -1 to 1 | Added to the pan of the voice in its own range, then limited to -1 to 1 | No |
| Engine value | Sampler and kit: the parameter `Pitch`. Synthesizer: the parameter `Cutoff`. | Yes, with `NoteValue::Engine` |

The level is not a term of the sum in `vave-mod`. As a term, a note at 40% on an instrument whose level is at 50% would be silent. This answers question 2 in Section 11 of `docs/design/modulation.md`. The level still drives connections through `Source::NoteLevel`.

The pan is left out of that sum too, because `vave-mod` adds it to the normalized value from 0 to 1. On a range from -1 to 1, a note pan of 0.5 would already reach the right end.

`Pitch` runs from -32 to 32 semitones. One step of the engine value, which has 64 on each side, is then exactly one semitone.

### 4.6. Later Synthesizer Engines

FM, wavetable, and physical modelling (OD-13, OD-57) use the same functions, voices, takeover, envelopes, and glide as the virtual analogue engine. Only the source of the sound and the parameter table differ. FM and wavetable need no memory per voice beyond the state of their kernels.

Physical modelling also needs a short delay line per voice, which holds one period of the lowest note:

| Line of 16-bit samples | Lowest pitch (calculated) | 4 voices of a track | 4 tracks |
| --- | --- | --- | --- |
| 1,024 | 43.1 Hz | 8 KiB | 32 KiB |
| 2,048 | 21.5 Hz | 16 KiB | 64 KiB |

The proposal is 1,024 samples, for which Section 11 reserves the memory. A line that runs at half the rate for low notes, as the delay kernel does, reaches 21.5 Hz in the same memory.

- The lines belong to the track and not to the instrument, because a slot holds two instrument states (Section 9) and lines inside them would take the memory twice. Only one instrument is rendered at a time, so one set suffices.
- `TickContext` lends the lines to `render`, which then takes the context as `&mut`. This changes the inside of the crate and not its interface.
- A takeover needs no second line, because the new note excites the sounding line again. A note in a free voice first writes its excitation over the part of the line that it uses, so nothing old is heard.

The first version has no such lines. The number of cycles is unknown, because no kernel exists.

## 5. Voices

### 5.1. Choice of a Voice

| Instrument | Free voice | No free voice |
| --- | --- | --- |
| Sampler | The one voice, if it is silent | The sounding chop becomes a tail |
| Kit | The lowest free index, unless the same hit sounds | The same hit of the kit if it sounds, then the quietest, then the oldest, ends in the ring-down (PROP-18) |
| Synthesizer | The lowest free index | The quietest released voice, then the oldest held one, is taken over |

- A new hit first replaces the same hit, even if another voice is free, so a roll on one hit uses one voice. Any hit can be replaced at any time, so no hit is too young. Only a hit that is replaced in the tick in which it would start is dropped (Section 5.6).
- The loudness of a voice is the present value of its envelope times all its gains, and for a voice in its attack the value that the attack ends at. Without this rule, a voice that has just started would always be the quietest. Between equal voices, the oldest is chosen.
- The engine finds the voice of a note end by its `NoteId`. An end whose note was dropped or replaced finds none and does nothing. A voice forgets the `NoteId` at the end of its note, because a hit can sound until another note has the same one.
- Each choice takes the largest number of voices that may sound, for `Voices` of the synthesizer and for a lower limit from outside. A voice counts as free only while fewer sound (proposal).
- When the limit falls, the instrument calls `surplus_hit` or `surplus_note` until the result is `None`. Each call names the voice that the table would replace and marks it as leaving. A leaving voice fades out and does not count towards the limit any more (proposal).
- A new note takes a leaving voice only while fewer voices stay than the limit allows and no voice is free. It takes the quietest one, which then stays. If as many stay as the limit allows, the note replaces one of those by the table, so a lower limit is reached as soon as the leaving voices are silent and is kept from then on (proposal).
- A note that starts in this tick never leaves. The instrument therefore looks for surplus voices before the events of a tick: in `limit_voices`, and at the end of `finish_tick` for a lower value of `Voices` (proposal).
- The loudness of a voice is unknown until its note has started. The choice never asks for it: a hit that starts in the same tick gives way only if no other hit stays, and then the one that was placed first does (proposal).
- `Voices::oldest_first` gives the sounding voices in the order in which their notes were placed, which the choke of the kit needs (Section 4.3).
- The instrument passes the loudness of its voices as a function, so the choice needs no knowledge of envelopes and gains.

### 5.2. Tails

The sampler moves the replaced chop into a tail. The tail keeps its decoder, its gains, and its last values, and the fade kernel of `vave-dsp` lowers its gains to 0. If the chop was already fading out before its end, the tail goes on with that fade. The kit has no tails, because its hits end in the ring-down of Section 5.6. Both call `end_voice` and then `note_on` for the index, so the modulation envelopes of the new note start from 0.

- The fade begins at the start of the tick that contains the new note, and the new note starts on its exact frame. The fade is thus up to one tick early, which keeps frame offsets out of the fade kernel.
- A chop is too young to be replaced before it is one fade length old, counted from its exact first frame. The sampler has one voice, so it drops and counts a chop that starts within one fade length of one that still sounds. A chop that starts in a later tick than the one in which the last one has ended is not dropped. In the same tick the voice is not free yet, so a note in the last frames of that tick is dropped if the chop that ends is younger than one fade.
- The tail keeps the level that the envelope has when the fade begins, and stops at a missing or damaged recording. It counts no fault, because its note has started long before (proposal).

The second rule guarantees that the tail is free whenever a note replaces a chop, so a new note never cuts a fade off. The guarantee does not cover a chop that ends at a `load` (Section 9). The tail begins at or before the first frame of the chop that replaces it, and it lasts one fade length. For this, the sampler calls `Tail::start` before `Tail::add` in the tick of the new note. If it started the tail after that tick, some tails would be cut off, as a test shows. When that chop is old enough to be replaced, the tail has ended. The choice therefore does not ask whether the tail sounds. Because a fade lasts at least one tick, which the crate checks at compile time, a chop starts at most once per tick.

The rejected alternative was a pool of tails with stealing. A stolen tail clicks, or needs a tail of its own.

### 5.3. Length of a Fade

A fade over one control tick is too short. A reviewer of this project measured several fades in a simulation on 2026-12-23. A full-scale sine of 55 Hz was cut at its peak. The signal was weighted with a Hann window of 2,048 frames, whose middle is the frame at which the fade begins. The table gives the energy between 500 Hz and 2 kHz relative to all energy of the weighted signal:

| Fade | 500 Hz to 2 kHz (measured in simulation) |
| --- | --- |
| Linear, 32 frames | -23.3 dB |
| Linear, 128 frames | -39.1 dB |
| Linear, 441 frames | -51.3 dB |
| Half a cosine, 441 frames | -69.4 dB |

Only the fade kernel defines the length and the shape, and the engine reads the length from a constant of that kernel. The default is half a cosine over 256 frames, or 5.8 ms, in straight parts of 32 frames, whatever the length of a tick is.

The simulation of Section 12.1 repeats these four values to within 0.1 dB. For half a cosine in straight parts, it gives the values below. Each one is the largest for sines of 40 and 55 Hz whose fade begins at any of 16 phases:

| Fade | Part | 500 Hz to 2 kHz (simulated) | Above 2 kHz (simulated) |
| --- | --- | --- | --- |
| 256 frames, which is `FadeOut` | 32 frames | -55.0 dB | -66.4 dB |
| 384 frames | 32 frames | -62.2 dB | -73.4 dB |
| 448 frames | 32 frames | -64.2 dB | -75.3 dB |
| 256 frames | 64 frames | -43.6 dB | -63.2 dB |
| 384 frames | 64 frames | -50.7 dB | -69.1 dB |
| 448 frames | 64 frames | -52.5 dB | -70.8 dB |

The rule is to take the shortest of 256, 384, and 448 frames that meets the limit of Section 12.1, or 448 if none does. These are whole numbers of ticks of 32 and of 64 frames. The rule selects 384 frames in parts of 32. `FadeOut` keeps 256 frames until the owner has chosen a fade by ear, and until then it misses the provisional limit by 5.0 dB. A longer fade also lengthens the time in which a chop cannot be replaced (Section 5.2).

For sines of 110 and 200 Hz, the fade over 256 frames gives -55.1 and -52.4 dB, and the one over 384 frames gives -62.5 and -60.2 dB. A crossfade of 256 frames from a sine of 40 or 55 Hz to the same sine through a filter gives -59.6 dB or less through a low-pass filter at 100 Hz or 1 kHz, and -55.0 dB or less through a high-pass filter at 1 kHz (simulated).

Near its cutoff, a filter turns the phase, and the crossfade changes more than a fade-out does. The slot gives these values for the same sines and a filter at 71 Hz with a resonance of 1.5, at the worst of 8 phases (measured on the host):

| Output | Switched off | Switched on |
| --- | --- | --- |
| `Low` | -59.5 dB | -57.8 dB |
| `Band` | -54.2 dB | -58.7 dB |
| `High` | -49.0 dB | -55.9 dB |

The kernel `Filter` fades between its outputs by itself, so a change of `Type` in a slot starts no second filter. It gives these values with the same filter, at 8 phases for the slot and 16 for the kernel (measured on the host). A change over one tick, as before, clicked at -24 to -20 dB in a slot and at -23 to -15 dB in a voice (measured in a review):

| From | To | Slot | Kernel |
| --- | --- | --- | --- |
| `Low` | `Band` | -55.3 dB | -55.2 dB |
| `Low` | `High` | -52.3 dB | -52.2 dB |
| `Band` | `Low` | -51.2 dB | -51.1 dB |
| `Band` | `High` | -54.9 dB | -54.8 dB |
| `High` | `Low` | -49.4 dB | -49.3 dB |
| `High` | `Band` | -52.3 dB | -52.3 dB |

These values hold only for this filter. A cutoff and a resonance that turn or raise the tone more can give a louder click, and no test covers all settings.

### 5.4. Takeover in the Synthesizer

A synthesizer voice needs no tail. The oscillators keep their phase, the filter keeps its state, and the envelope starts its attack from its present level, so the signal does not jump. The engine calls `note_on` without `end_voice`, for which `vave-mod` starts its envelopes from their present level too. A tail would cost a second voice for the length of the fade.

The new note can have another level v. At a takeover, the engine therefore multiplies the level of the envelope by the old v^2 and divides it by the new one, so the loudness goes on from where it is. If the result is above 1, the decay starts at once. Without this step, the gain would move over one tick, which clicks as the linear fade over 32 frames in Section 5.3 does.

Above 1, the level falls towards the sustain level with the set decay, but no faster than the shortest release. From 1 down, the set decay applies. Without this limit, a decay of 2 ms gives -25.5 dB for a takeover from v = 1 to 0.5, about as much as the ramp over one tick (simulated).

With it, a takeover by a quieter note gives at most -45.0 dB, the value of the shortest release (Section 6). From v = 1 to 0.5 with a sustain level of 1, it gives -47.8 dB for a decay of up to 30 ms and -52.6 dB for one of 50 ms. A decay shorter than 30 ms still makes its own corner where the level passes 1, as in every note. With a decay of 2 ms to a sustain level of 0, the same takeover gives -37.3 dB for this reason (simulated, for sines of 40 and 55 Hz in the measure of Section 5.3).

A voice that started in the same tick cannot be taken over, and a note that finds no other voice is dropped. A voice then stores at most three frames per tick: the end of the old note, the start of the new one, and its end.

`Retrigger` decides whether the amplitude envelope starts again. When it is off, a note whose glide says `PreviousNote::Connected` keeps the envelope going in a takeover (legato). The modulators of `vave-mod` restart with every note in both cases.

### 5.5. Glide

The sequencer gives each note the pitch from which it glides (Section 7.4 of `docs/design/sequencer.md`). The voice holds the progress x from 0 to 1 and adds frames / (time x `SAMPLE_RATE`) in each tick, so a time that is modulated during a glide causes no jump. The pitch is to + (from - to) s(x):

| Curve | s(x) | Meaning (OD-47) |
| --- | --- | --- |
| `Even` | 1 - x | The same interval in the same time |
| `Settling` | (2^(-8x) - 2^-8) / (1 - 2^-8) | Starts fast, settles slowly, and ends exactly at the new pitch |

- A glide time of 0 or a note without a starting pitch starts at its own pitch. With `Glide when` at `Connected`, a note after a rest does too.
- If the note takes over the voice that still glides to the starting pitch, the glide begins at the present pitch of that voice. The pitch would otherwise jump there first.
- The frequency changes once per tick, for the value at its end. If a listening test finds audible stairs in a fast glide, the voice divides the tick into parts while x is below 1.

An adjustable curve (OD-47) becomes a further parameter.

### 5.6. Ring-Down of the Kit

A replaced hit stops at once, and a signal that starts from its last samples falls to 0 in its place (OD-62). Choked hits and hits that have died away end in the same way (proposal). The kernel `RingDown` of `vave-dsp` holds one such signal for each channel of a kit and adds every hit that stops to it. Its cost therefore hardly depends on how many hits are replaced, and a hit can be replaced while others still ring down.

The kernel divides the last 64 samples of the hit into two parts:

| Part | How it is found | How it ends |
| --- | --- | --- |
| Low part, all of a sine up to 200 Hz and nothing of one from 235 Hz up | A curve of the second degree through the last 4 of 8 averages, each of 8 samples. The more all 8 averages bend relative to their size, the smaller is the part. | It goes on with its value and its slope and falls like a critically damped filter of the second order with a time constant of 72 frames, or 1.6 ms. |
| Rest, such as the noise of a cymbal or a tone above the low part | The last sample minus the low part | It falls from its value with a time constant of 6 frames, or 0.14 ms. The brighter the sound, the further it swings to the other side, so that its average comes near 0 and it adds no thump. |

A straight stretch of samples looks the same in a slow sine and in a fast triangle, so 32 samples cannot tell the two apart. In 64 samples, a triangle from 450 Hz up always has a corner. The low part ends in exact silence after 1,280 frames, and the rest after 96.

These rules for the kit are a proposal:

- The replaced hit stops at the start of the tick that contains the new note, and the new hit starts on its exact frame. Frame offsets therefore stay out of the kernel.
- A hit renders its ticks, before its gain, into two buffers of its own in turn. The two buffers hold its last 64 samples whenever a tick starts, so no copy is needed. With ticks of 64 frames, one buffer is enough. A hit that ends one tick after its start counts the older buffer as silence, because that one still holds the hit before it.
- If a hit is replaced in the tick in which it would start, it has made no sound yet. It is counted as dropped, and only the later one starts. If 5 hits start in the same frame, one of the first four gives way by the order of Section 5.1.

The next table compares the ring-down with the full fade of 256 frames and with a hard cut. The tones have full scale. The signal is weighted with a Blackman-Harris window of 4,096 frames, whose middle is the frame at which the hit stops. Each value is the worst of 64 phases, or of 200 noises, relative to a full-scale sine (measured in simulation). The thump is the level from 30 to 200 Hz, and the click the level from 2 to 8 kHz:

| Sound | Thump: fade | Thump: ring-down | Thump: hard cut | Click: fade | Click: ring-down | Click: hard cut |
| --- | --- | --- | --- | --- | --- | --- |
| Sine, 55 Hz | -2 dB | -2 dB | -3 dB | -71 dB | -84 dB | -28 dB |
| Sine, 110 Hz | -2 dB | -2 dB | -3 dB | -70 dB | -79 dB | -28 dB |
| Sine, 200 Hz | -6 dB | -3 dB | -6 dB | -71 dB | -71 dB | -28 dB |
| Sine, 220 Hz | -13 dB | -9 dB | -11 dB | -71 dB | -50 dB | -28 dB |
| Sine, 240 Hz | -19 dB | -14 dB | -15 dB | -71 dB | -44 dB | -28 dB |
| Sine, 262 Hz | -23 dB | -16 dB | -17 dB | -71 dB | -44 dB | -28 dB |
| Sine, 300 Hz | -29 dB | -18 dB | -19 dB | -72 dB | -43 dB | -28 dB |
| Sine, 340 Hz | -35 dB | -20 dB | -21 dB | -71 dB | -43 dB | -28 dB |
| Sine, 400 Hz | -48 dB | -21 dB | -22 dB | -72 dB | -41 dB | -28 dB |
| Sine, 600 Hz | -70 dB | -26 dB | -27 dB | -66 dB | -32 dB | -28 dB |
| Sine, 1,200 Hz | -66 dB | -33 dB | -33 dB | -63 dB | -29 dB | -26 dB |
| Triangle, 262 Hz | -24 dB | -5 dB | -19 dB | -39 dB | -39 dB | -28 dB |
| Triangle, 350 Hz | -39 dB | -4 dB | -23 dB | -36 dB | -35 dB | -27 dB |
| Triangle, 450 Hz | -57 dB | -25 dB | -26 dB | -30 dB | -30 dB | -26 dB |
| Triangle, 600 Hz | -72 dB | -29 dB | -29 dB | -31 dB | -28 dB | -26 dB |
| Noise above 7 kHz | -90 dB | -50 dB | -50 dB | -13 dB | -14 dB | -14 dB |

- For a sine, the thump of the ring-down lies at most 3 dB above that of a hard cut. The difference is largest at 200 and 210 Hz, where the low part still goes on.
- A tone of about 200 to 400 Hz with long straight flanks thumps much more than after a hard cut. A flank that lasts about 64 samples or longer can count as a low tone. The table after this list shows this for triangles and for the tone of a hit.
- From about 220 Hz up, a tone clicks more than after the full fade, and always less than after a hard cut.

The tone of a hit has such flanks when its `FmPair` has a ratio of 1, which is the default, and an index of about 0.1 to 0.5. A recording can hold such a tone too. The last column shows a trial in which the kernel read the last 128 samples (all values simulated, as above):

| Tone | Thump: ring-down | Thump: hard cut | Thump: ring-down with 128 samples |
| --- | --- | --- | --- |
| FM, 220 Hz, index 0.1 | -5.1 dB | -11.0 dB | -7.9 dB |
| FM, 220 Hz, index 0.3 | -5.2 dB | -11.1 dB | -5.5 dB |
| FM, 240 Hz, index 0.5 | -5.4 dB | -14.8 dB | -8.8 dB |
| FM, 262 Hz, index 0.3 | -5.7 dB | -16.5 dB | -15.9 dB |
| FM, 300 Hz, index 0.5 | -5.0 dB | -18.8 dB | -17.8 dB |
| FM, 350 Hz, index 0.5 | -4.2 dB | -20.7 dB | -19.6 dB |
| FM, 400 Hz, index 0.5 | -3.6 dB | -22.2 dB | -21.2 dB |
| Triangle, 262 Hz | -4.6 dB | -18.7 dB | -18.4 dB |
| Triangle, 350 Hz | -3.7 dB | -23.0 dB | -22.4 dB |

For decaying hits with a sweep, a reviewer of this project found a thump that is 1 to 7 dB above that of a hard cut on average, and 19.7 dB above it in the worst single stop, at 240 Hz with a sweep of 12 semitones and an index of 0.5. The trial used 126 other hits, from 180 to 350 Hz with an index of 0.1 to 0.5, and stopped each at 200 ticks (simulated):

| Thump above that of a hard cut | 64 samples | 128 samples |
| --- | --- | --- |
| Mean of all stops | 2.2 dB | 0.8 dB |
| Largest mean power of one hit | 9.7 dB | 2.2 dB |
| Worst single stop | 28.2 dB | 11.0 dB |

So 128 samples cure steady tones from about 262 Hz up, but not those from 200 to 240 Hz, and they shorten the problem for hits with a sweep without ending it. They would also double the buffers of a hit, and two kits would no longer fit into the limit of Section 11. The kernel therefore keeps 64 samples (proposal).

The present kernel trades thump for click. An earlier version read 32 samples and let tones up to about 340 Hz go on. For the sines below, the present one thumps 5 to 10 dB less and clicks 7 to 10 dB more between 500 Hz and 8 kHz, where the click of these tones is strongest:

| Sine | Thump: earlier | Thump: present | Click, 500 Hz to 8 kHz: earlier | Click: present | Click: hard cut |
| --- | --- | --- | --- | --- | --- |
| 220 Hz | -4.7 dB | -9.2 dB | -36.9 dB | -29.0 dB | -20.3 dB |
| 262 Hz | -6.1 dB | -16.2 dB | -33.6 dB | -23.6 dB | -20.0 dB |
| 300 Hz | -7.7 dB | -18.2 dB | -30.2 dB | -22.8 dB | -19.6 dB |

By the measure of Section 5.3, a sine of 55 Hz gives -57 dB when it stops at its peak, and -50 dB at the worst phase (measured in simulation). The second value misses the provisional limit of -60 dB, so the click test of Section 12.2 leaves out the kit. The kit has limits of its own instead, because the owner judged the ring-down by ear. They heard the present kernel on 2026-12-24 with recorded drums and FM tones, beside the full fade, and said that all of it sounds fine (OD-62).

A hit can become louder after it stops. A sine that stops while it rises goes on rising, to at most 2.5 times the peak of its last 32 samples. The peak stays within 1.2 times the amplitude of the sine. For the triangles from 200 to 400 Hz, it reaches 1.7 times their amplitude. The FM tone of 300 Hz with a ratio of 1 and an index of 0.5 reaches 1.41 times its amplitude, and the one of 400 Hz 1.68 times. The worst input that a search found, among all inputs within full scale, reaches 1.97 times full scale (all measured in simulation). Sines from 235 Hz up, triangles from 450 Hz up, and noise fall at once. The peaks of several replaced hits and of the new one can add up, so the mixer and the limiter need the headroom for them. A limit of 1.25 times the peak of the last samples was tried. It raised the click of a sine of 55 Hz between 2 and 8 kHz by 18 dB, so the kernel has none.

The drum models suit the ring-down better than the FM tone does. A trial stopped each of the 27 presets of `vave_dsp::drums` at 200 ticks (simulated, relative to a hard cut at the same frame):

| Sounds | Thump, mean of all stops | Thump, worst single stop |
| --- | --- | --- |
| 808 bass drums | At most 0.7 dB more | 10.7 dB more, with the short one. The long one has 2.3 dB. |
| 909 bass drums | 0.7 dB more | 3.9 dB more |
| 808 toms and congas | At most 2.0 dB more | 7.9 dB more, with the low conga |
| 909 toms | At most 1.0 dB more | 3.5 dB more |
| Snares of both machines | The same | 1.8 dB more |

The thump of the hi-hats, cymbal, and claps is at most -33 dB. No model clicks more than 0.4 dB louder than after a hard cut, and the bass drums click 20 to 56 dB less on average.

The sampler uses the same kernel for a chop that a plan ends (Section 10.1). A chop that another chop replaces could use it too, because the one voice of the sampler also renders whole ticks. The sampler would then need no tail, and no chop would be too young. OD-62 covers drum hits only, so replaced chops keep their fade until question 8 in Section 16 is answered.

## 6. Amplitude Envelopes

The amplitude envelope belongs to the engine, because it follows the frame of a note (Section 5 of `docs/design/modulation.md`). The kernel `Envelope` of `vave-dsp` serves all three instruments. It computes one value per frame from the value before, so its result does not depend on how a tick is divided.

- Attack: a straight line from the present level to 1. The time belongs to the way from 0 to 1.
- Decay and release: the distance to the sustain level or to 0 falls by 60 dB in the set time, so the factor per frame is 2^(-9.966 / (time x `SAMPLE_RATE`)).
- End: below 0.0001, or -80 dBFS, a release becomes exactly 0 and the voice ends. The same holds for a decay to a sustain level of 0, with which both envelopes of a drum hit end.
- New times and a new sustain level apply from the next tick on and never move the level itself.

`start` begins the attack from the present level, and `scale` multiplies that level. A result of `scale` that is not finite becomes 1, so a wrong ratio cannot make a voice unusable. A takeover calls both (Section 5.4), and a legato note only `scale`. `level` and `is_rising` give what the choice of a voice needs (Section 5.1).

The ranges of the parameter types limit the attack to at least 1 ms and the decay to at least 2 ms (proposal). The limit of the decay is meant for both decays of a drum hit and holds for the synthesizer too.

The simulation of Section 12.1 decides the minimum of the release (proposal). A release begins with a corner, which makes a click. The rule is:

1. The minimum is the shortest of 30, 40, 60, 80, and 100 ms that meets the limit of Section 12.1.
2. If none meets it, the minimum stays at 30 ms until the owner has listened to it (question 1 in Section 16). The measured value for 30 ms is then the limit of the click test for a release.

No release meets the limit, so the minimum is 30 ms and the limit of the click test for a release is -45.0 dB. The table gives the largest value for sines of 40 and 55 Hz, in the measure of Section 5.3. It covers 16 phases, as there:

| Release | 500 Hz to 2 kHz (simulated) | Above 2 kHz (simulated) |
| --- | --- | --- |
| 30 ms | -45.0 dB | -62.8 dB |
| 40 ms | -47.7 dB | -65.5 dB |
| 60 ms | -51.5 dB | -69.3 dB |
| 80 ms | -54.2 dB | -72.0 dB |
| 100 ms | -56.3 dB | -74.1 dB |

The click test does not apply to an attack or to the decay of a hit, because a click can be the wanted sound there.

## 7. Parameters

### 7.1. Declaration

Each module has one constant table, made with `ModuleDescriptor::declare`. The tables are public statics, so that the screen and `vave-project` can read them. Projects store the kind and the numbers, which are never reused. A range or a curve can never change after the first release (Section 3 of `docs/design/modulation.md`). A list can get new entries at its end, but no entry is ever moved or removed, because projects store the index of a choice (Section 5.6 of `docs/design/project-format.md`). Section 3.4 of that document lists all rules, and a test of `vave-project` compares the tables with a recorded file.

| Place | Kinds |
| --- | --- |
| `Place::Instrument` | 1 sampler, 2 drum kit, 3 virtual analogue synthesizer |
| `Place::Insert` | 1 filter, 2 distortion, 3 EQ, 4 compressor, 5 gate, 6 ring modulator |
| `Place::Channel` | 0 channel |
| Shared place 0, which belongs to no track | 0 mixer (Section 8.2) |

A later module takes the next free number of its place. A synthesizer track also holds `MELODIC_EFFECTS` of `vave-seq` in `Place::NoteEffects`. For breaks and drums, this place stays empty until the rhythm effects exist (OD-33).

The tables of the crate also give each parameter a unit for the screen (proposal). Levels have `Decibels`, widths, `Mix`, `Sustain`, the feedback of the delay, and the shares and `Drive` of the drum models `Percent`, and pans, ratios, resonances, and radians `None`. `Drive` of the inserts has `None` too, because its curve gives decibels and `Unit::Decibels` stands for a gain factor.

In the tables below, "voice" marks a parameter with `per_voice`, and "choice" one with `Curve::Choices` and `Access::AutomatedOnly`. All others exist once per track and can be modulated. The default is the `Norm` nearest to the stated value, and for a choice the result of `Norm::for_choice`. All ranges and defaults are proposals (question 2 in Section 16).

### 7.2. Tables of the Instruments

Sampler:

| Number | Name | Curve and range | Default | Kind |
| --- | --- | --- | --- | --- |
| 0 | `Speed` | `Keep pitch`, `Follow tempo` | `Keep pitch` | Choice |
| 1 | `Pitch` | `Linear`, -32 to 32 semitones | 0 | Voice, `NoteValue::Engine` |
| 2 | `Attack` | `Square`, 0 to 0.1 s | 1 ms | Track |
| 3 | `Release` | `Square`, 0 to 1 s | 30 ms | Track |
| 4 | `Level` | `Decibels`, -60 to 0 dB | 0 dB | Voice |
| 5 | `Pan` | `Linear`, -1 to 1 | 0 | Voice |

A third choice of `Speed` is planned (Section 4.2.6). All six parameters apply to every chop of the track. The chops themselves are not parameters (Section 4.2.2). An earlier version had the choices `Sample` and `Slices` as numbers 0 and 1. No project has been saved yet, so their numbers are used again.

The drum kit has 15 parameters for each hit h from 0 to 7, with the number 16 h + n, and one for all hits. The names start with the number of the hit, such as `1 Decay`:

| n | Name | Curve and range | Default |
| --- | --- | --- | --- |
| 0 | `Sample` | Choice of `Off`, `1` to `64`, `Noise`, and the 15 model entries below, read in the first tick of a note | `Off` |
| 1 | `Smp level` | `Decibels`, -60 to 0 dB | 0 dB |
| 2 | `Smp pitch` | `Linear`, -32 to 32 semitones | 0 |
| 3 | `Tone level` | `Decibels`, -60 to 0 dB | 0 dB |
| 4 | `Tone freq` | `Exponential`, 20 Hz, 8 octaves | 60 Hz |
| 5 | `Sweep` | `Linear`, 0 to 48 semitones | 24 |
| 6 | `Sweep time` | `Square`, 0 to 1 s | 50 ms |
| 7 | `FM ratio` | `Exponential`, 0.125, 7 octaves | 1 |
| 8 | `FM index` | `Linear`, 0 to 10 radians | 0 |
| 9 | `Decay` | `Square`, 0 to 4 s | 0.4 s |
| 10 | `Level` | `Decibels`, -60 to 0 dB | 0 dB |
| 11 | `Pan` | `Linear`, -1 to 1 | 0 |
| 12 | `Smp decay` | `Square`, 0 to 4 s | 0.4 s |
| 13 | `Feedback` | `Linear`, 0 to 1 radian | 0 |
| 14 | `Choke` | Choice of `Off`, `1` to `4`, read in the first tick of a note | `Off` |

OD-63 decides that the parameters 12 to 14 exist. Their names, curves, ranges, lists, and defaults are proposals:

- `Smp decay` has the curve, range, and default of `Decay`. At the defaults, both parts therefore fall together, as under one decay for the whole hit. A longer recording needs a higher `Smp decay`. A default of 4 s was rejected, because the hit would occupy its voice for seconds after a short recording has ended.
- `Feedback` covers the range of the type `Feedback` in `vave_dsp::fm`. The name `FM feedback` with the number of the hit would exceed the 12 characters of a name.
- `Choke` has 4 groups, because 8 hits form at most 4 groups of two or more.

`Noise` has the index 65 in `Sample`, after the recordings, so the index of each recording stays equal to its number. The model entries follow it. The 81 entries fit in the 128 that `Curve::Choices` allows, and a project stores the index (Section 5.6 of `docs/design/project-format.md`). The `Sample` of the sampler has no such entry.

With a model entry, the numbers 1 to 9, 12, and 13 have the names, curves, and defaults of the model (proposal, Section 4.3.2). `Level`, `Pan`, and `Choke` stay as they are. The defaults are the values of a preset of `vave_dsp::drums::presets`:

| Index | Entry | Kernel and kind | Preset with the defaults |
| --- | --- | --- | --- |
| 66 | `808 kick` | `Kick`, `Kick808` | `KICK_808` |
| 67 | `909 kick` | `Kick`, `Kick909` | `KICK_909` |
| 68 | `808 tom` | `Kick`, `Tom808` | `LOW_TOM_808` |
| 69 | `909 tom` | `Snare`, `Tom909` | `LOW_TOM_909` |
| 70 | `808 snare` | `Snare`, `Snare808` | `SNARE_808` |
| 71 | `909 snare` | `Snare`, `Snare909` | `SNARE_909` |
| 72 | `808 rim` | `Snare`, `Rim808` | `RIM_808` |
| 73 | `909 rim` | `Snare`, `Rim909` | `RIM_909` |
| 74 | `808 claves` | `Snare`, `Claves808` | `CLAVES_808` |
| 75 | `808 hat cl` | `Metal`, `ClosedHat` | `CLOSED_HAT_808` |
| 76 | `808 hat op` | `Metal`, `OpenHat` | `OPEN_HAT_808` |
| 77 | `808 cymbal` | `Metal`, `Cymbal` | `CYMBAL_808` |
| 78 | `808 cowbell` | `Metal`, `Cowbell` | `COWBELL_808` |
| 79 | `808 clap` | `Clap`, `Clap808` | `CLAP_808` |
| 80 | `909 clap` | `Clap`, `Clap909` | `CLAP_909` |

The next table gives the name of each number, and the one after it the curves. A dash marks a number that the model does not read, and the interface hides it:

| n | `Kick` | `Snare` | `Metal` | `Clap` |
| --- | --- | --- | --- | --- |
| 1 | `Clk level` | `Nse level` | `Tail level` | `Tail level` |
| 2 | `Clk tone` | `Nse tone` | `Tone` | `Tone` |
| 3 | `Tone level` | `Tone level` | `Main level` | `Bst level` |
| 4 | `Tone freq` | `Tone freq` | `Low cut` | `Low cut` |
| 5 | `Sweep` | `Sweep` | - | `Spacing` |
| 6 | `Sweep time` | `Sweep time` | - | - |
| 7 | `Hold` | `Ratio` | `Bite` | - |
| 8 | `Clk noise` | `Balance` | - | - |
| 9 | `Decay` | `Decay` | `Decay` | `Bst decay` |
| 12 | `Clk decay` | `Nse decay` | `Tail decay` | `Tail decay` |
| 13 | `Drive` | `Drive` | - | - |

| Names | Curve and range |
| --- | --- |
| All that end in `level` | `Decibels`, -60 to 0 dB |
| `Clk tone`, `Nse tone`, `Tone`, `Low cut` | `Linear`, -32 to 32 semitones from the filter of the machine |
| `Tone freq`, `Sweep`, `Sweep time`, `Ratio` | As `Tone freq`, `Sweep`, `Sweep time`, and `FM ratio` above |
| `Decay`, `Clk decay`, `Nse decay`, and `Tail decay` of `Clap` | `Square`, 0 to 4 s |
| `Bst decay` | `Square`, 0 to 0.5 s, because the last burst takes 5 to 6 times as long |
| `Decay` and `Tail decay` of `Metal` | `Square`, 0 to 8 s, because the cymbal of the 808 rings for more than 4 s |
| `Hold` | `Square`, 0 to 0.25 s |
| `Spacing` | `Exponential`, 2 ms, 4.643856 octaves, which ends at 50 ms |
| `Clk noise`, `Balance`, `Bite`, `Drive` | `Linear`, 0 to 1 |

- `Clk` stands for click, `Nse` for noise, and `Bst` for burst, because the number of the hit leaves 10 characters for a name.
- Times of a model are the times of a fall by 60 dB. `Clk noise` is the share of noise in the click, `Balance` the share of the second sine, and `Bite` the strength of the uneven amplifier.
- The hi-hats have no tail, so `Tail level` and `Tail decay` have no effect on them.
- `Sample` and `Choke` are choices for each model, and no other number is one. This has to stay so, because a project stores a choice by its index and all other values as steps (Section 5.6 of `docs/design/project-format.md`). The descriptors that `vave-mod` and `vave-project` read therefore need no knowledge of the models. For the interface, `model_descriptor` returns the descriptor of a number for an entry of `Sample`. The kit converts the value that the curve of the hit gives back to the stored one, and applies the curve of the model.
- Two machines share one table for each kernel, so a new kind of an existing kernel is only a new entry at the end of the list. The LinnDrum, which comes next for the owner (OD-93), needs none, because it plays recordings.

Number 15 is `Pitch`, `Linear` from -32 to 32 semitones, per voice, with `NoteValue::Engine`. For the hit that the voice plays, it shifts the tone and either the recording or the brightness of the noise, or a model as Section 4.3.2 states. The parameters of the hits exist once per track, because an entry per voice for 8 hits would multiply the targets (Section 4 of `docs/design/modulation.md`).

The kit has 8 x 15 + 1 = 121 parameters of the 128 that an instrument may have, and no hit has a free number. A 16th parameter per hit would leave no room for the one that all hits share, because 8 x 16 = 128. No hit therefore uses n = 15, and `Pitch` takes the first of these numbers. The other 7, which are 31, 47, 63, 79, 95, 111, and 127, are free for parameters that all hits share. All numbers stay below 128, which keeps the stored kit within the size that `docs/design/project-format.md` allows for an instrument.

Synthesizer:

| Number | Name | Curve and range | Default | Kind |
| --- | --- | --- | --- | --- |
| 0, 2 | `Osc 1 shape`, `Osc 2 shape` | `Saw`, `Pulse` | `Saw` | Choice |
| 1, 3 | `Osc 1 width`, `Osc 2 width` | `Linear`, 0.05 to 0.95 | 0.5 | Voice |
| 4 | `Interval` | `Linear`, -24 to 24 semitones | 0 | Voice |
| 5 | `Mix` | `Linear`, 0 to 1 | 0.5 | Voice |
| 6 | `Pitch` | `Linear`, -32 to 32 semitones | 0 | Voice |
| 7 | `Filter` | `Low`, `Band`, `High` | `Low` | Choice |
| 8 | `Cutoff` | `Exponential`, 20 Hz, 9.965784 octaves | 2,000 Hz | Voice, `NoteValue::Engine` |
| 9 | `Resonance` | `Exponential`, 0.5, 6.321928 octaves | 0.7 | Voice |
| 10, 11 | `Attack`, `Decay` | `Square`, 0 to 10 s | 5 ms, 0.4 s | Track |
| 12 | `Sustain` | `Linear`, 0 to 1 | 0.7 | Track |
| 13 | `Release` | `Square`, 0 to 10 s | 0.2 s | Track |
| 14 | `Voices` | `1` to `4` | `4` | Choice |
| 15 | `Retrigger` | `On`, `Off` | `On` | Choice |
| 16 | `Glide time` | `Square`, 0 to 5 s | 0 s | Track |
| 17 | `Glide curve` | `Even`, `Settling` | `Even` | Choice |
| 19 | `Level` | `Decibels`, -60 to 0 dB | -12 dB | Voice |
| 18 | `Glide when` | `Always`, `Connected` | `Always` | Choice |
| 20 | `Pan` | `Linear`, -1 to 1 | 0 | Voice |
| 21 | `Unison` | `Off`, `On` | `Off` | Choice |
| 22 | `Detune` | `Square`, 0 to 1 semitone | 0.16 semitones | Track |
| 23 | `Spread` | `Linear`, 0 to 1 | 0.5 | Track |

The numbers from 24 to 127 are free.

### 7.3. Tables of the Inserts and the Channel

| Module | Number | Name | Curve and range | Default |
| --- | --- | --- | --- | --- |
| Each insert | 0 | `On` | Choice of `On`, `Off` | `On` |
| Filter | 1 | `Type` | Choice of `Low`, `Band`, `High` | `Low` |
| Filter | 2 | `Cutoff` | As in the synthesizer, once per track | 20,000 Hz |
| Filter | 3 | `Resonance` | As in the synthesizer, once per track | 0.7 |
| Distortion | 1 | `Drive` | `Linear`, 0 to 36 dB | 0 dB |
| Distortion | 2 | `Level` | `Decibels`, -60 to 0 dB | 0 dB |
| EQ | 1, 3, 6, 9 | `Low freq`, `Mid 1 freq`, `Mid 2 freq`, `High freq` | `Exponential`, 40 to 16,000 Hz | 100, 500, 2,500, and 8,000 Hz |
| EQ | 2, 4, 7, 10 | `Low gain`, `Mid 1 gain`, `Mid 2 gain`, `High gain` | `Linear`, -18 to 18 dB | 0 dB |
| EQ | 5, 8 | `Mid 1 Q`, `Mid 2 Q` | `Exponential`, 0.25 to 4 | 1 |
| Compressor | 1 | `Threshold` | `Linear`, -60 to 0 dBFS | 0 dBFS |
| Compressor | 2 | `Ratio` | `Exponential`, 1 to 20 | 4 |
| Compressor | 3 | `Knee` | `Linear`, 0 to 24 dB | 6 dB |
| Compressor | 4 | `Attack` | `Exponential`, 0.001 to 0.2 s | 0.01 s |
| Compressor | 5 | `Release` | `Exponential`, 0.01 to 2 s | 0.1 s |
| Compressor | 6 | `Makeup` | `Linear`, 0 to 24 dB | 0 dB |
| Compressor | 7 | Kept for the source of a sidechain | | |
| Gate | 1 | `Threshold` | `Linear`, -80 to 0 dBFS | -80 dBFS |
| Gate | 2 | `Floor` | `Decibels`, -60 to 0 dB | 0, which is silent |
| Gate | 3 | `Attack` | `Exponential`, 0.001 to 0.2 s | 0.001 s |
| Gate | 4 | `Hold` | `Square`, 0 to 0.5 s | 0.05 s |
| Gate | 5 | `Release` | `Exponential`, 0.01 to 2 s | 0.1 s |
| Gate | 6 | Kept for the source of a sidechain | | |
| Ring modulator | 1 | `Frequency` | `Exponential`, 4 to 8,192 Hz | 256 Hz |
| Ring modulator | 2 | `Mix` | `Linear`, 0 to 1 | 0 |
| Channel | 0 to 3 | The macros | `MACRO_PARAMETERS` | 0 |
| Channel | 4 | `Level` | `Decibels`, -60 to 0 dB | -6 dB |
| Channel | 5 | `Pan` | `Linear`, -1 to 1 | 0 |
| Channel | 6, 7 | `Delay send`, `Reverb send` | `Decibels`, -60 to 0 dB | 0, which is silent |

The kinds are 1 for the filter, 2 for the distortion, 3 for the EQ, 4 for the compressor, 5 for the gate, and 6 for the ring modulator. The rows from the EQ to the ring modulator are proposals. Every parameter but `On` and `Type` takes modulators.

- A new insert leaves a sound almost as it is, so it changes the sound only when a knob turns. The compressor already turns peaks above -3 dBFS down a little, because of its knee, and the gate closes below -80 dBFS.
- `Floor` is the gain of the closed gate. The gate opens at the threshold and closes 6 dB below it, once the hold time has passed. This distance is fixed. A hold of half a period keeps the gate open for a low tone, which is 13 ms for 40 Hz.
- The time constants are those of the gain. After this time, 63% of the change has taken effect.
- The EQ uses 11 of the 12 places that `INSERT_PARAMETERS` allows.
- Decibels that are no level have a `Linear` curve and no unit in their descriptor, as `Drive` does.

The channel uses all 8 places that `CHANNEL_PARAMETERS` allows, so a further one needs a larger count. The distortion has no mix with the dry signal, because its antialiasing delays the sound by half a sample and the sum would lose treble.

### 7.4. From a Tick to the Kernels

When a module enters the patch, the engine takes the `ParameterIndex` of each of its numbers from `Patch::parameters`, which goes through the table once, and keeps them in an array. The kit needs no array. It takes the values of all its hits with `TrackModulation::track_values` as one slice, once in each tick. In a tick, it calls `voice_value` for parameters per voice and `track_value` for all others, and only for modules, voices, and hits that sound.

- The engine limits each value to `MIN` and `MAX` of the kernel type before it calls the constructor. A curve can end just outside the range through rounding, and a fallback to `MIN` would then turn an open filter into a closed one.
- A new voice creates its kernels with `new`, so nothing ramps from the values of an earlier note. A sounding voice calls `set`, and the kernels and gains ramp over one tick.
- A large jump of a level or a pan still moves over one tick only, whether the user, a lane, or a modulator causes it. On a loud low tone, it can click as the linear fade over 32 frames in Section 5.3 does. Question 1 in Section 11 of `docs/design/modulation.md` covers this.
- The pan of a voice is an equal-power pan: the angle is (pan + 1) / 8 of a turn, the left gain its cosine, and the right gain its sine. The pan of the channel is a balance, which lowers only the opposite side: min(1, 1 - pan) on the left and min(1, 1 + pan) on the right.

## 8. Effects

### 8.1. Insert Slots

`Insert` is an enum with the variants `Empty`, `Filter`, `Distortion`, `Eq`, `Compressor`, `Gate`, and `RingModulator`. Chorus and the other filters (OD-8) become further variants. `InsertSlot` holds the present insert and the one that leaves, and the track calls `process` on its three slots in order.

Every insert is a type with the same three functions, and nothing outside the module `insert` tells one kind from another:

| Function | Task |
| --- | --- |
| `new(context, place)` | Finds the parameters of the module in `place`, reads them, and creates the kernels at rest |
| `set(context)` | Moves the kernels to the values of the present tick |
| `process(left, right)` | Changes one tick of both channels in place |

The compressor and the gate also have `start_from(left, right)`, which the slot calls with the first tick before it processes it:

- The compressor starts with the reduction for the highest peak of this tick. Without it, a loud sound would get the whole makeup gain before the attack turns it down.
- The gate starts open if this peak reaches the threshold. Without it, a sound above the threshold would get a hole as long as the attack.
- A tick lasts 0.7 ms, so a low tone can enter near its zero crossing. The compressor then starts with less reduction, and the gate starts closed.

A new insert needs its table, its type, and a variant with its arms in `Insert`. Number 0 of each table is `On`, which only the slot reads. A slot that is off counts as one without an insert, so these rules cover both a switch and a change of the module:

- `On` set to `Off` crossfades to the unchanged signal. After the fade, the slot runs no kernel. Set to `On` again, the kernels start at rest.
- A new slot takes the insert of the patch in its first tick without a crossfade, so the first note of a project already has its effect (proposal).
- `PatchChange::Module` crossfades also to a module of the same kind. The slot cannot see this in the patch, so the track calls `InsertSlot::renew`.
- A `load` crossfades only the slots whose kind changes. In the others, the new values of the whole patch move over one tick, which can click (question 19 in Section 16).
- A new value of a parameter moves over a tick and starts no crossfade, whether a knob, a lane, or a modulator causes it. The `Type` of the filter is the exception, because the kernel fades from one output to the other over 256 frames. A crossfade of the slot for `Type` was rejected. With the filter of the click test, it clicks 0 to 4 dB less, but it needs a second filter, and it adds 18,000 cycles in place of 10,400 for the length of the fade. Other filters turn this around: of 792 cases at a high resonance, 12 miss the limit of -48.5 dB with the fade in the kernel, and 159 with the crossfade of the slot (measured in a review).
- A module of an unknown kind acts as none and counts one `UnknownModule` when it enters the slot.

A slot takes 504 bytes with both states and the crossfade (measured on the host), of the 512 that Section 11 allows. The EQ is the largest insert.

`just device-cost` estimates these costs of the slots in one block, by the calibrated value at `opt-level = 3`. One slot holds the insert, and the other two are empty. The input is noise, and for the distortion quiet noise, which costs it the most. "Still" means that no parameter moves, and "moving" that every parameter that a modulator can move changes in each tick:

| Insert | Slots, still | Slots, moving | Slots and modulation, still | Slots and modulation, moving |
| --- | --- | --- | --- | --- |
| None | 2,510 | - | 12,606 | - |
| Filter | 11,986 | 13,258 | 22,082 | 24,556 |
| Distortion | 18,238 | 21,222 | 28,334 | 32,400 |
| EQ | 31,116 | 44,224 | 41,212 | 58,866 |
| Compressor | 11,444 | 11,442 | 21,540 | 24,240 |
| Gate | 8,452 | 8,452 | 18,548 | 20,970 |
| Ring modulator | 9,936 | 11,234 | 20,032 | 22,360 |

The figures come from a build with trial kernels for all these cases. The kernels `insert-*` of the image cover the moving cases and an EQ at rest, and the code around them shifts the figures by a few hundred cycles. The costs add up: distortion, compressor, and EQ need 55,778 still and 71,868 moving, and three EQs 88,328 and 127,652 (calculated). Section 5.6 of `docs/design/benchmark.md` says which mixes fit into a song.

- EQ: a moving parameter of any band makes the kernel compute all four bands again, twice in each tick, and once more at its start. A filter that follows an envelope is therefore cheaper as a `Filter` than as a band of the EQ.
- Compressor and gate: a moving parameter costs nothing in the kernel, because both compute their settings in each tick in any case.
- Quiet input: a distortion takes 3,200 more than with loud noise, because it uses another path when the driven input changes by less than 0.01 from one frame to the next. A gate takes 180 more, and the others the same (both estimated in an earlier build).

A change of the insert runs the old and the new one for 256 frames, and a change to the EQ for 512. The new EQ hears the input for the first 256 of them without being heard, because it starts at rest and rings at the frequencies that it raises. This makes the change longer and no block dearer. These figures are for the block in which the change begins, with the creation of the new kernel:

| Change | Slots | Slots and modulation |
| --- | --- | --- |
| One slot, from none to the filter | 24,160 | 42,894 |
| One slot, from the filter to the distortion | 36,828 | 55,570 |
| One slot, from the distortion to the EQ | 65,325 | 91,307 |
| One slot, from the EQ to the compressor | 51,000 | 73,665 |
| One slot, from the compressor to the gate | 28,851 | 50,383 |
| One slot, from the gate to the ring modulator | 27,335 | 46,258 |
| One slot, from a distortion to a new one | 42,505 | 61,123 |
| One slot, from an EQ to a new one, the dearest of one slot | 78,943 | 104,925 |
| Three slots at once, from three EQs to a new EQ, a filter, and a compressor | 176,084 | 210,982 |
| Three slots at once, from three EQs to three distortions | 163,214 | 188,398 |
| Three slots at once, from three distortions to three EQs | 192,706 | 237,181 |
| Three slots at once, from three EQs to three new ones, the dearest | 231,809 | 276,284 |

The modulation is dearer in such a block, because the patch changes too. The other figures leave out this block. The kernel `inserts` changes three slots at once and takes 169,201 with the modulation in its slowest block. The other cases come from trials with other modules in it. A change of a filter's `Type` takes 10,400 more for the length of its fade (measured in an earlier build).

Section 5.5 of `docs/design/benchmark.md` lists the quiet passage as a trial beside the load, and an estimate of the worst case has to add it. The kernel `inserts` needs 1,432 bytes of stack, by the frames of its functions in the linked image. The deepest path goes through a moving EQ, which takes 648 bytes below the function of the slot, and the slot itself 596.

The tests turn each knob by one step of 1/128 under a sine of 55 Hz, and change every insert but the distortion into every other one under 40 and 55 Hz. The values are the loudest clicks in the measure of Section 12.1, whose limit is -48.5 dB (measured in simulation):

| Event | Loudest click |
| --- | --- |
| Step of the EQ | -51.1 dB, for `Mid 1 gain` |
| Step of the compressor | -59.4 dB, for `Makeup` |
| Step of the gate, without an opening | -78.0 dB, for `Hold` |
| Step of `Mix` of the ring modulator | -65.3 dB |
| Step of the filter | -68.3 dB, for `Cutoff` |
| Step of the distortion | -49.6 dB, for `Drive`, whose new overtones count too |
| Change of the insert | -48.9 dB, from the closed gate to the EQ |

A new insert of the same kind is tested with single parameters that lie far from the old ones. The loudest click is -49.7 dB, for an EQ whose `Low gain` goes from 0 to 18 dB. A compressor with a threshold of -40 dBFS and a makeup gain of 24 dB that enters an empty slot gives -63.5 dB (both measured in simulation).

The EQ needs the whole 256 frames before its change. With 128, a peak of 550 Hz with 18 dB and a Q of 1 clicks at -39.5 dB, and with 256 at -56.3 dB (measured in simulation).

Some cases stay outside these tests:

- A change to an EQ with a narrow boost clicks, because the boost still rings after 256 frames. Of 360 settings of one band, 8 miss the limit under 40 and 55 Hz. All are peaks from 378 to 800 Hz with 13 or 18 dB and a Q of 2 or 4. The loudest gives -30.6 dB, at 550 Hz with 18 dB and a Q of 4 (measured in simulation).
- The gate opens as fast as its attack asks for, and a fast attack clicks on a low tone: -30.0 dB at 1 ms, -43.6 dB at 10 ms, and -46.2 dB at 27 ms. The shortest release gives -57.9 dB. The default of 1 ms lets the start of a drum hit through.
- An EQ that raises the treble of a sound also raises the click of a change to it. With a high shelf of 7 dB from 100 Hz and a ring modulator that turns the sound upside down before the change, the click reaches -45.7 dB.
- A step of a level out of silence, to -60 dB, has no sound to compare it with.
- A step of the ring modulator's frequency keeps the phase of the sine, so the sound has no jump.

A gain of the EQ that jumps by 36 dB within one tick clicks at -34.0 dB in the kernel, by the energy above 5 kHz beside a sine of 1 kHz. Coefficients for groups of 8 frames in place of 16 give -37.0 dB, but this raised the cost of the four EQs of the full load from 168,424 to 184,008 cycles in a trial (both measured on the host and in the emulator). A modulator, a lane, a single new value, and a `load` with an EQ in the same slot can make such a jump, and a new EQ through `PatchChange::Module` cannot. A step of a knob has the limit of the table above.

An effect with a delay line, such as a comb filter, gets a fixed buffer per slot (Section 6.3 of `docs/design/architecture.md`). Section 11 reserves its memory. The first version has no such buffer. Two inserts with a line cannot crossfade in one slot, because the slot has one line. The first such effect decides whether the old one then fades to the unchanged signal first.

A sidechain (OD-9, OD-44) reads the output of another track, so it breaks the independence of the tracks. It will read the previous block of that track, so it is one block (2.9 ms) late. It does not exist yet, and these places are ready for it:

- Format: the parameter `Source` gets number 7 in the compressor and 6 in the gate, with the own track as its first choice. A project that was saved before has no value for it and takes the default, so the format keeps its version (Section 3.3 of `docs/design/project-format.md`).
- Slot: `InsertSlot::process` gets the `TickContext` in each tick, also while an insert leaves. The context will lend the blocks of the other tracks.
- Kernels: `Compressor` and `Gate` of `vave-dsp` share the type `Follower` there. It finds the peak of a frame in one function and applies the gain in another one. A variant of `process` with a second pair of slices for the peaks changes neither the state nor the parameters.

An envelope follower is only one tick late when it follows its own track, because that track has just rendered the tick before (Section 5 of `docs/design/modulation.md`). Another track may run later or on the other core, so only its previous block is sure to be complete. A follower of another track is therefore one block late too.

### 8.2. Mixer

The parameters of the mixer belong to no track, so no modulator and no lane reaches them (OD-14). They use the same descriptors in one public table, and `MixerChange` sets one number to a `Norm`. The screen and `vave-project` therefore treat them like all others.

| Number | Name | Curve and range | Default |
| --- | --- | --- | --- |
| 0 | `Delay note` | Choice of `Free`, `1/32`, `1/16T`, `1/16`, `1/8T`, `1/16.`, `1/8`, `1/4T`, `1/8.`, `1/4`, `1/2` | `1/8.` |
| 1 | `Delay time` | `Exponential`, 0.002 s, 8.965784 octaves, for `Free` | 0.35 s |
| 2 | `Feedback` | `Linear`, 0 to 0.95 | 0.4 |
| 3 | `Delay level` | `Decibels`, -60 to 0 dB | 0 dB |
| 4 | `Decay` | `Exponential`, 0.2 s, 6.643856 octaves | 2 s |
| 5 | `Reverb level` | `Decibels`, -60 to 0 dB | 0 dB |
| 6 | `Master level` | `Decibels`, -60 to 0 dB | 0 dB |
| 8 to 11 | `Mute 1` to `Mute 4` | Choice of `Off`, `On` | `Off` |

T is a triplet, and a full stop marks a dotted note. Number 7 is free.

A project stores the mixer as one shared module: shared place 0, kind 0, with the numbers of this table. `MixerChange` uses the same numbers, so there is nothing to convert. After a load, the firmware sends one `MixerChange` for each number of the table. If shared place 0 is empty, it sends the defaults.

Shared places 1 to 7 stay empty in the first version. A shared module holds at most 12 parameters, so the EQ and the compressor of the master chain (OD-9) become modules in places of their own. `MixerChange` then also gets the place.

- The channel sets the level and the pan of a track and gives the levels of its two sends to the mixer. The gains and the sends move in a straight line over each tick.
- The sends take the signal after the level, pan, and mute of the channel, so a quieter track also sends less.
- The return of the reverb has a fixed factor of 0.25. Full-scale noise at the longest decay gave a peak of 3.1 (Section 3.2 of `docs/design/benchmark.md`), which this factor brings below 1 for one track that sends at full level. Several tracks together can exceed 1, and the limiter then lowers the output.
- The tempo is the difference between the positions of the first and the last tick of a block, divided by the ticks between them. The positions are rounded, so a steady song gives slightly different values. A new value therefore counts only if it differs from the last one by more than 0.001% (proposal). The smallest step of the tempo is 0.003% at 300 BPM, where it is smallest. Each track measures the tempo in the same way. The sequencer changes the tempo only at frame 0 of a block and a jump lies before the first of these positions, so the engine needs no further event. The positions go on while playback is stopped. If they do not move, the last tempo stays.
- A synchronized delay longer than the line is halved until it fits. The delay kernel glides to each new time by itself. A change below 0.25 frames is left out, because the measured tempo of a steady song differs a little from block to block.
- The mixer sets its kernels once per block.
- `Delay level`, `Reverb level`, and `Master level` move to a new value in a straight line over the 128 frames of the next block (proposal). A turned knob gives a new value in each block, so the line goes on without a break.

The level of the mix gives these clicks in the measure of Section 12.1 (measured on the host). The limit is -54.5 dB. The second column applies to a line over the first 32 frames of the block, which was rejected:

| Turn of `Master level` | Line over 128 frames | Line over 32 frames |
| --- | --- | --- |
| One step of 0.5 dB | -65.2 dB | -50.9 dB |
| One step of 1 dB | -59.2 dB | -44.9 dB |
| One step of 2 dB | -53.4 dB | -39.0 dB |
| Slow turn, 0.1 dB in each of 8 blocks, which is 34 dB/s | -82.0 dB | -62.7 dB |
| Fast turn, 1 dB in each of 8 blocks, which is 345 dB/s | -61.8 dB | -43.1 dB |
| Very fast turn, 2 dB in each of 8 blocks, which takes 87 ms for the whole range | -55.7 dB | -37.5 dB |
| From 0 to -60 dB at once | -37.4 dB | -23.0 dB |

A single step of more than about 1.7 dB therefore exceeds the limit (calculated). Such a step comes from a jump of the value and not from a turned knob, so the engine does not smooth it further.

#### 8.2.1. Mute, Solo, and Throws

The mixer has a mute and a solo for each track, and a throw of a track to the delay or to the reverb, which is meant to last while a key is held. These functions and all rules of this section are proposals.

| State | Effect | Belongs to |
| --- | --- | --- |
| Mute | The track is silent. | The project, as parameters 8 to 11 of the mixer |
| Solo | While any track is solo, every track that is not solo is silent. Several tracks can be solo. | The performance |
| Delay throw, reverb throw | The track goes to the effect at 0 dB, whatever its send is. | The performance |

- A mute wins over a solo and over a throw. A track that is mute and solo is therefore silent, and the others that are not solo are silent too.
- A throw goes to the top of the range of the send, so it never lowers a send. When it ends, the send returns to its present value, which a modulator may have moved meanwhile.
- Mute, solo, and throws act on what the effects hear. The repeats of the delay and the echoes of the reverb ring on, also while another track is solo. The rejected alternative silences the returns of both effects, which cuts the tail that a performer wants to keep after a mute.
- `Performance` holds solo and throws. The firmware passes the whole state with each block and does not send changes, so a lost job leaves no key stuck. After a load it starts as `Performance::NONE`.

Each of these states moves its gain along the curve of the fade kernel, in 256 frames or 5.8 ms. The kernel `Switch` of `vave-dsp` holds that gain. Its value moves in a straight line between points that are 32 frames apart. If a state changes during a movement, that movement ends first, and then only the last choice counts. A key that is pressed and released within 5.8 ms can therefore do nothing. The first block starts with the present states and without a movement.

The loudest click of a mute and of a solo is -55.0 dB, and that of a throw from a send of 0.25 is -54.9 dB, in the measure of Section 12.1 (measured on the host). The limit is -54.5 dB. The figures hold for a gain that begins to fall in the middle of the window of the measure. The end of a mute also gives -55.0 dB, for a gain that has risen fully in the middle of the window, which is the mirror image. Elsewhere in the window, the same movement gives other values, because the measure compares it with the energy of the sound that the window holds. A send that falls to 0 in a straight line over one tick exceeds the limit by more than 20 dB.

#### 8.2.2. Level Meters

`TrackAudio::finish` finds the largest absolute value of each channel of a track once for each block and stores it in `TrackReport`. The value is taken after level and pan and before mute and solo, so a performer sees that a silent track plays (proposal).

The engine has no decay. The screen is slower than the blocks, so the firmware on CPU0 keeps the largest value since the last drawing, and lets the bar fall as time passes (proposal).

#### 8.2.3. Cost

The kernel `mixer` plays 8 blocks of noise on four tracks. Level, pan, and sends move in each tick. In two of the blocks, the mutes and throws of all tracks and all parameters of the mixer move at once. `just device-cost` estimates these cycles by the calibrated value. The columns of the kernel give the largest value of each stage in any of its blocks, and the others give the slowest block of the full load. The firmware uses `opt-level = 3`:

| Stage | At `"s"` | Hand-made stage of the full load | At 3 | Hand-made stage at 3 |
| --- | --- | --- | --- | --- |
| Four channels, with the peaks | 28,272 | 19,488 | 20,362 | 15,144 |
| `Sum` | 38,702 | 16,717 | 40,817 | 16,717 |
| `DelaySend` | 84,757 | 76,546 | 54,935 | 49,596 |
| `ReverbSend` | 115,748 | 101,295 | 90,010 | 80,377 |
| `Master` | 12,605 | 9,059 | 11,305 | 7,457 |
| All | 280,084 | 223,105 | 217,429 | 169,291 |

The hand-made stages belong to `vave-kernels`, which stays at `"s"`.

With the real stages, the slowest block of the full load therefore costs at most about 57,000 cycles more at `"s"` and 48,000 more at 3 (calculated from the table, and not from a load with these stages). That is the worst case of the kernel, in which all gains, the decay, and all levels move, and it adds up stages that need the most in different blocks. `Sum` uses a shorter loop for each bus whose gains rest, adds without a product while no track is muted, and clears a bus to which no track goes.

These changes saved cycles without a change of any bit of the output. The figures are for the slowest block of an earlier version of the kernel, in which no mute moved, so they are lower than those of the first table:

| Change | At `"s"` | At 3 |
| --- | --- | --- |
| `Sum`: groups of four frames, no copied tables, and no call for a switch that rests | 50,691 to 34,217 | 32,469 to 30,946 |
| Peaks in groups of four samples | 31,104 to 26,884 | 24,560 to 19,692 |
| Sum of the effects in `Master`, in groups of four frames | 13,377 to 12,438 | 13,945 to 11,066 |

These ideas were rejected:

- Both channels of a bus in one pass, so that each gain is added up once: 34,059 cycles in place of 34,217, because the values do not fit into the registers.
- Peaks from every second frame: a tone at a quarter of the sample rate can have all samples of one half at 0, so the error has no limit. The check for samples that are not finite needs every sample too.
- The level of an effect as a factor in `Master`: it saves nothing in a block in which the user turns that level, so the worst case stays.

By the call graph of the image, the kernel needs 2,176 bytes of stack, and its largest frame, that of the reverb, has 1,080 bytes. Both keep the limits of Section 11.1.

### 8.3. Safety Limiter

The limiter is the last step, and no parameter can switch it off. It is the kernel `Limiter` of `vave-dsp`. For each frame, it finds the louder channel, lowers the gain of both at once if that channel would exceed the ceiling, and lets the gain recover with a time constant of 100 ms. A final limit to the ceiling catches rounding, and a sample that is not finite becomes 0.

- For every input, each sample of the output lies between -0.891 and 0.891, which is -1 dBFS (proposal).
- It adds no delay. An instant attack distorts loud peaks, which is acceptable for a safety function.
- The gain is 0 while a sample is more than about 150 dB above the ceiling, because an `f32` cannot hold the exact gain beside 1. Such a sample becomes silence.
- It does not remove an offset: a constant input of 1,000 gives a constant output of 0.891. Question 10 in Section 16 covers this.
- After its creation, the master stays silent until its first block and then rises over 4,096 frames, or 93 ms.

The distortion of a steady sine is all energy beside the sine from 20 Hz to 20 kHz, relative to the sine. A plain clip at the ceiling gives the same value for each of these frequencies (measured on the host):

| Sine above the ceiling | 40 Hz | 55 Hz | 110 Hz | 220 Hz | Plain clip |
| --- | --- | --- | --- | --- | --- |
| 3 dB | -37.3 dB (1.4%) | -39.7 dB (1.0%) | -45.2 dB (0.5%) | -50.8 dB (0.3%) | -17.5 dB (13%) |
| 6 dB | -30.6 dB (3.0%) | -32.8 dB (2.3%) | -38.0 dB (1.3%) | -43.5 dB (0.7%) | -12.7 dB (23%) |
| 12 dB | -23.0 dB (7.0%) | -25.0 dB (5.6%) | -29.7 dB (3.3%) | -34.8 dB (1.8%) | -9.0 dB (35%) |

The gain recovers a little between two peaks of a low tone, so each peak is bent again. A longer recovery would distort less and keep the sound quiet for longer after a peak.

One gain for the whole mix also makes it pump. A simulated kick at 6 dB above the ceiling lowers a quiet pad by 5.9 dB, and the pad is within 1 dB of its level again after 160 ms. After a single sample far above the ceiling, the gain needs 10.5 ms to reach -20 dB, 69.5 ms to reach -6 dB, and 222 ms to reach -1 dB (measured on the host).

The rejected alternatives were the compressor of `vave-dsp`, whose attack of at least 1 ms lets peaks through, and a limiter that looks ahead, which sounds better but adds delay. The latter belongs to the full master chain (OD-9), ahead of this limiter.

The ceiling limits the level of the signal and not the loudness of the speaker or the headphones. The owner chooses the first volume of an audible build.

## 9. Changes During Playback

This section describes the goal. Step 15 of Section 15 brings the parts of it that are missing. Until then, these rules hold:

- A change of the instrument to another kind, and each `load`, start the new instrument at once, without a fade. The old sound stops within a tick, which can click.
- After a `load`, the insert slots whose kind changes crossfade as they do after a single change, and the gains of the channel ramp from where they were.
- A new instrument plays the notes that start in the same block.
- A single change that sets the same kind of instrument again keeps the voices.

The firmware owns the `Patch` of each track and passes the changes of a block in `TrackInput`. The engine applies them before the events of the first tick. A block has at most 32 changes per track, which is the constant `PATCH_CHANGES`. A track applies the first 32 of a longer list. The rest is lost, and one refused change counts for all of it (proposal). A caller sends a whole kit, which is about 121 changes, as a `load`.

| Change | What is heard |
| --- | --- |
| Base value, connection, modulator | The value ramps over one tick |
| Choice, such as a filter type | The kernel fades or spreads the step itself |
| Insert, also a new one of the same kind | Old and new insert process the same signal, and the output crossfades over one fade length. A crossfade to an EQ begins one fade length later (Section 8.1). |
| Instrument | The old instrument fades out, and then the new one starts |
| Whole patch | All sounding voices end. The rest is as above for each module of another kind, in one block. An insert of the same kind takes its new values over one tick. |

A slot for a module holds two states: the present module and the one that leaves. The one that leaves is frozen, because its parameters are no longer in the patch.

- While an instrument leaves, only the old one is rendered. The new one accepts notes, and those that wait start together when the fade ends. They are late by at most one fade length (proposal). The rejected alternative was to render both, which would make the most expensive block still more expensive.
- An insert crossfade costs one more insert for the length of a fade, or of two fades for a change to an EQ. If an insert changes again during it, the present insert freezes, and the newest choice follows when the crossfade has ended. Choices in between are skipped.
- A new instrument of the same kind, set by a single change, keeps its voices and ramps to the new values. The sequencer ends the notes of the old instrument (rule 4 in Section 7.2 of `docs/design/sequencer.md`).

A whole patch needs several hundred single changes, and the track would play a mixture of two patches while they arrive. `TrackModulation::load` therefore takes a `Patch` at once, ends all voices, and clears the segments.

- All voices of the engine end at a `load`: a chop as a tail, a hit in the ring-down, and a synthesizer voice in the shortest release or at once. This is also so when the instrument stays the same. A voice that went on would read 0 for each parameter that something moves, from the next tick on.
- A `load` can end a chop while the tail still holds an older one, because the age of the chop does not matter there. Step 15 of Section 15 decides what happens then: the older tail stops at once, or the chop does.
- The firmware calls `Sequencer::resend_lanes` for the track, so that the lanes go on (Section 10 of `docs/design/sequencer.md`).

The firmware loads the patch of at most one track per block, because preparing the targets makes that tick expensive.

The limits of OD-49 and OD-52 concern several tracks, which the engine renders independently. The function `check_instruments` takes the kinds of the 4 tracks and returns an error for a second sampler or a third drum kit. The firmware calls it before each change of an instrument. `vave-project` does not call it, although it takes `Chop` and `Chops` from this crate. It checks the same limits in each load and save, against its catalogue, which uses `SAMPLER_TRACKS` (Section 3.4 of `docs/design/project-format.md`). `DRUM_TRACKS` joins with the drum kit.

## 10. Faults

### 10.1. Overload

The owner gave the direction (OD-94) and the order (OD-95). Everything else in this section is a proposal. The module `overload` holds the plan, the table of costs, and the pressure. No track or firmware uses them yet: no track reports its voices, and no firmware measures the time of a block. Each instrument can end voices for a plan, but only tests and kernels make it do so. All cycles are calibrated estimates at `opt-level = 3` in thousands per block (Section 5.6 of `docs/design/benchmark.md`), until the unit has measured them.

Two mechanisms work together:

- The budget acts before a block is late. Each voice has a known cost. If a new note would exceed the budget of its core, older voices end first.
- The pressure acts after a block took more than its limit. It covers wrong estimates and lowers the budget.

Neither changes the ordinary limits, and `limit_voices` stays for a limit from outside. A fifth drum hit, a fifth note of a synthesizer, and `Voices` keep the rules of Section 5.1.

#### Costs

The table is in `overload::costs`, with the origin of each figure, and nowhere else. The hits take the figures of four equal hits in Section 4.3.5, rounded up. Three kinds differ from them. The later blocks of a bass drum take the kernel of its model, which gives 2 more. A cymbal takes what the kernel `kit-models` leaves for it beside 3 snares, and a hi-hat the figure of a single hit with the same supplement, because both have to pay for the shared oscillators alone. A single hit costs up to 5 less than the table says. The unit replaces all of them. `just check-device-cost-table` compares the table with the estimates of the kernels, and fails if a figure is more than 2% lower, or more than 10% higher. For the plan itself, the ring-down of a kit, and the further ends and later blocks of the ring-down of a synthesizer, which are small, 80% is allowed. It does not see these figures, because no kernel measures them alone:

- a hit with a tone alone, and one with noise
- the ring-down of a sampler, which counts as that of a synthesizer, and the later blocks of the ring-down of a kit
- the snare and the cymbal of a usual patch, of which it sees only the sum of 3 snares and a cymbal
- the difference between a hit that starts and one that sounds, of which it sees only the sum of 4 hits
- the end of a bass drum, whose ring-down costs more than that of the hits in the kernels
- the level, the pan, and the settings of a single hit, for which it adds a constant

The fixed cost of a track is the sum of `CHANNEL` and one `InsertKind::cost` for each slot. The channel includes three empty slots. An EQ has two kinds, `EqAtRest` and `Eq`, because one whose bands move costs more than one at rest. The caller of the plan has to say which one it is.

The function `plan` relies on no value. The table rounds up to thousands, and to hundreds for a ring-down and for the plan itself. The examples below use the nearest figures of the synthesizer, which are 32 for a new voice and 27 for each later block if every parameter moves, and 28 and 23 with a usual patch.

- The cost of a voice depends on the instrument, the model, and the settings, and not on a clock. Which settings of a synthesizer count as a usual patch is still open. The caller of the plan has to decide it.
- A new voice is charged for its start, which includes 3 for the start of its modulators and, for a chop, the samples that the decoder has to pass. From its second block on, it is charged only its running cost. A held note therefore does not take room that it no longer needs.
- The part of the modulation that depends on the number of voices is not measured. The plan counts it as fixed, so ending a voice frees a little more than the plan assumes.

#### Order

Each voice is in one of three states:

| State | Meaning |
| --- | --- |
| Held | Its key is down, or it does not listen to the key and has not ended, as a drum hit |
| Released | Its key is up, and it plays its release |
| Leaving | A lower limit or `Voices` has already ended it, and it plays the shortest release |

One voice of each track is protected. It is the most recently triggered held voice. If no voice is held, it is the most recently triggered released one, because that voice is then the only sound of the track that goes on. A leaving voice is never protected. The notes that start in the block count as the newest voices.

While the budget of a core is exceeded, the first of these goes:

1. The least recently triggered voice on that core that is not protected. Once all of these from earlier blocks have ended, the new notes follow in the same order, and such a note never starts.
2. The least recently triggered protected voice, if it is not a new note.

A voice that need not go stays. If a dear voice goes after a cheap one and frees enough alone, the cheap one is kept. The function reaches both rules by working from the other end. It starts with the last new note of each track and adds the protected voices, the other new notes, and the other voices, in this order and each group from the newest to the oldest. It leaves out what does not fit and goes on with the next one. A protected voice is therefore lost only if it does not fit beside the last new notes and the protected voices that are newer, whatever else ends.

The last new note of each track always starts, even if it does not fit. What happens if these notes alone exceed the budget is described below.

Of voices that started on the same frame, the one on the first track goes first, and within a track the one with the lowest index. New notes on the same frame go in the order in which they start. The choice is therefore always the same.

The rules lead to two results that the words of the owner do not name. In some blocks with a cut, a voice stays although a newer one goes, and in others a new note never starts. A simulation played random songs on the two tracks of one core, with notes of random length and chords of up to 4, at pressure 0 and by the table of costs. It counts a skipped note as newer than every voice that stays. It charged each track 62 for its channel and inserts, against the 57 of the examples below (measured on the host):

| Core and tracks | Blocks with a cut in which an older voice stays or a new note is skipped | Blocks with a cut in which a new note is skipped |
| --- | --- | --- |
| CPU0, sampler and synthesizer | 85% | 70% |
| CPU0, two synthesizers | 58% | 39% |
| CPU1, kit and synthesizer | 35% | 1% |

These songs are much denser than real ones, so 5 to 9% of their blocks have a cut.

These consequences are readings of this project and not words of the owner:

- A chord loses its oldest notes first, and its last note stays while any other voice can go. A note in unison loses one voice after another and keeps sounding.
- A held bass is the newest held voice of its track, so step 1 never ends it, however old it is. The same holds for a note that rings out alone after its key is up.
- The sampler plays one chop at a time, so step 1 never ends a chop.
- If each of the two tracks has one voice and a new note starts on one of them, step 1 ends the older voice of the same track. This is the change that is heard least, because the new note covers the end of the old one and nothing on the other track disappears.
- If the new note starts on a silent track, both voices are protected. Step 2 then ends the voice of the other track, which can be a held bass. It happens only if one voice for each track does not fit.

Each core renders two tracks, so each example has two:

| Tracks of the core | New note | What ends first |
| --- | --- | --- |
| A pad of 4 notes, and a bass that was held before the pad | A new bass note, with the first one still held | The first bass note, which is the oldest voice and no longer protected |
| The same | A fifth note on the pad | The oldest note of the pad |
| A held bass, and a kit with a ringing cymbal and an older snare | A kick | The snare, then the cymbal |
| A bass note that rings out after its key is up, and a kit with a ringing cymbal | A kick | The cymbal |
| A held bass, and a silent kit | Four hits in one tick | The first three hits never start, in this order, as far as needed. The last hit plays, and the bass stays while both fit. |

The present order for the ordinary limits takes the quietest released voice or hit first. Under overload, the trigger time is the better measure:

| Property | Quietest first | Least recently triggered first |
| --- | --- | --- |
| Comparison between tracks | Wrong, because inserts, the level of the track, and mutes come after the voice | Exact |
| What a track has to report | The loudness of each voice at that moment | The time of the trigger, which never changes |
| What is heard | The least, within one instrument | An old loud note can end while a new quiet one stays |
| A long pad or bass | Safe while it is loud | Needs the rule for the protected voice |

Within one instrument, the first column stays the better choice, so the ordinary limits keep it.

#### End of a Voice

A cancelled voice must not cost more than the ring-down in the block in which the new note starts. Otherwise the swap itself could make that block late:

| Instrument | End under overload | Cost after the end |
| --- | --- | --- |
| Kit | Ring-down, as for a replaced hit (Section 5.6) | Ring-down |
| Synthesizer, if the new note is on the same track and the ordinary rule takes over a voice | Takeover (Section 5.4) | None |
| Synthesizer, otherwise | Ring-down, as in the kit | Ring-down |
| Sampler, for a chop on the same track | Tail, as for every replaced chop (Section 5.2) | Counted in the 76 of a chop that replaces another one, and 28 in the next block |
| Sampler, for a note on another track (step 2) | Ring-down | Ring-down |

A ring-down takes up to 8.6 in its first block, with the choice of the voice, and about 3 in each of the 9 blocks after it (estimated with the kernel `synthesizer-endings`). One serves all voices of an instrument, so each further voice that ends adds at most 2.2 (estimated with a trial). The sampler counts the same. A chop without a low part takes only 3.6, and its ring-down is over in the same block (estimated with the kernel `sampler-ending`). In a kit, the first hit that ends takes up to 6 and each further one 1.6, because the kit does not choose a voice for it. The plan counts these cycles, so the first voice that ends on a track frees 18 of its 27, and each further one 25. It also counts the ring-downs and tails that still sound from earlier blocks.

The shortest release was rejected for the synthesizer. It lasts 30 ms, or 10 blocks, in which the voice costs as much as before, so it would free nothing when it matters. The tail of a chop lasts 2 blocks and has the same fault.

The ring-down in a synthesizer or a sampler needs a `RingDown` of 48 bytes and the last 64 samples of the voice. The next table compares the ways to end a voice. Each value is the added energy between 500 Hz and 2 kHz relative to all energy, as in Section 5.3, at the worst of 32 phases or notes. The voice comes from the real synthesizer, and the new note is left out (measured on the host):

| Sound | Ring-down | Hard cut | `FadeOut` over 256 frames |
| --- | --- | --- | --- |
| Loud saw of 55 Hz through a low-pass filter at 120 Hz | -38.5 dB | -15.6 dB | -39.8 dB |
| The same at 41 Hz | -37.7 dB | -15.9 dB | -38.5 dB |
| Two loud saws of 41 Hz through a low-pass filter at 900 Hz | -11.5 dB | -8.5 dB | -12.1 dB |
| Lowest note of a pad chord | -1.9 dB | -1.9 dB | -5.2 dB |
| Pluck, 125 ms after its start | -4.8 dB | -3.0 dB | -8.1 dB |

The sound of the last three rows has much energy of its own in this band. It is missing after the end, which the measure counts as well, so only the first two rows show a click alone. There the ring-down lies about 1 dB above the fade and 22 dB below a hard cut. It misses the limit of the click test for a release, which is -44.5 dB (Section 12.1), by 6 to 7 dB. The fade misses it by 5 to 6 dB. A `FadeOut` was not proposed, because the voice goes on for 2 blocks and costs 29 to 34 in each of them, without its modulation (calculated), so it frees nothing in time.

This project chose the ring-down for a stolen synthesizer voice, for these reasons:

- The owner heard all three ways in blind files (Section 3 of `docs/design/architecture.md`). The takes in which they heard clicks were the ones with the hard cut, by the key of the files. In the file with the plucks they heard no click, and one take as louder, which was the fade. The owner judged the sound and did not choose a method. The ring-down is a choice of this project, although it misses the limit above.
- It costs far less than the fade. It frees most of the cost of a voice in the block in which the new note starts.

The synthesizer and the sampler use the kernel `RingDown` that exists for the kit, one for all voices of an instrument. Each voice renders its ticks, before its gain, into two buffers in turn, as a hit does (Section 5.6). All three instruments hold these buffers in the shared type `voices::LastTicks`. If a note takes over a voice, the buffers are scaled from the old gain to the new one, so an end shortly after a takeover clicks no more than another one.

Both instruments have these functions for a plan:

- `voice_loads` describes the voices, and `is_ringing_down` says whether a ring-down sounds. `Sampler::has_tail` says the same of the tail of a replaced chop. The caller uses them between two blocks, and adds `RING_DOWN_LATER` and `TAIL` to `fixed`.
- `follow_plan` carries out the plan before the first tick of a block. A track without a plan never calls it, and an empty plan changes no bit of the sound.
- `note_on` drops each note that the plan leaves out, and returns `Placement::Dropped`, so the track can count it. The caller lists the notes in the order in which it starts them, without those that are silent. These are the notes at level 0 and those whose chop is not set. `Sampler::is_silent` tells them apart. A note that cannot play for another reason, such as a missing recording, counts and has to be on the list, although `note_on` then drops it.

A chop that ends for a note on another track has at most -49.5 dB in the measure of the table, at least 18 dB less than a hard cut (measured on the host with sines). Its sound in the ring-down has not been heard (question 16 in Section 16). The kit ends its hits for a plan with `Kit::end_hit`, and the track has to leave out the notes that the plan skips.

#### Two Cores

- Each core has its own budget: 371 for CPU0 and 742 for CPU1 (PROP-5), less 3% for the error of the estimate, less what the work of the other core adds, which is 18 and 36, and less 2 for the quick sum of the plan. That leaves 340 and 682. A common budget was rejected, because a voice that ends on one core does not help a late block on the other one.
- The order therefore applies among the tracks of one core. The owner said "for anyone", and a voice on the other core is the exception. The owner has been told this and has neither objected nor confirmed it (question 17 in Section 16). The division of Section 5.6 of `docs/design/benchmark.md` puts 2 tracks on each core.
- Each core plans its own two tracks before it renders them, so CPU0 pays only for its own plan. It needs the events of the block and nothing from the other core, so no load goes through the mailbox.
- Before a block, a track reports one `TrackLoad`: how its voices give way, its fixed cost, whether a ring-down sounds, each voice with its age, number, cost, and state, and the notes that start.
- A track carries out one `TrackPlan`: it ends the voices that `ends` names, and leaves out the notes that `skips` names when their events come. The voices end before its first tick, except those of a synthesizer that new notes take over.
- A skipped note counts as a dropped note in `TrackReport`, and its end finds no voice and does nothing (Section 5.1).
- An ended voice stops up to one block before the new note starts. This gap of at most 2.9 ms is part of the design.
- The plan depends only on the events of the block, the reports of the last block, and the pressures. It reads no clock and no loudness, so the same input gives the same output on every run, on the host, and on both cores.

The plan charges each track for the voices that can sound together after the new notes. `Sharing` says how voices give way:

| `Sharing` | Instrument | What counts |
| --- | --- | --- |
| `Hits` | Kit | The plan knows the number of each hit. A hit and its repetition (Section 5.1) count once, with the dearer one of both. Of more than 4 different hits, the 4 dearest count. Of the sounding and the new hits, as many end in the ring-down as cannot sound together at the end of the block. If the track says with `with_chokes` that a new hit is in the choke group of another one with a different number, the plan counts the end of every hit but one, because it does not know the groups. This adds at most 1.6 for each hit that does not end, so a voice can end too early in such a block |
| `Voices` | Synthesizer | The planner cannot know which voice the instrument takes over, because that depends on the loudness. It counts the dearest voices among the sounding and the new ones, as many as may sound. A new note takes over a voice that has to go, so only what is left of these ends in the ring-down. |
| `Single` | Sampler, and a synthesizer in unison | A new note replaces all voices but the leaving ones, and the end of these is a part of its cost. The leaving voices count beside it. Without a new note, all voices count. |

- The sum is never too low if the costs are right, and a voice can end a little too early.
- Each new note counts for its start, also if another one replaces it in the same block.
- A voice counts at least what its end costs. A new note of a synthesizer or a sampler counts at least what the voice costs that it takes over. A hit counts only its own cost, because the hit that it does not replace counts beside it. Keeping something therefore never makes a track cheaper. This is why the function can decide about one after the other, without a search.
- For `Voices`, the instrument has to give a new note the voices that the plan ends, before any other one, and end the rest in the ring-down. `Voices::follow` takes the plan for this, `Voices::next_to_end` names each voice that ends at once, and `Voices::start_note` gives away the others first.
- For `Hits`, the kit has to end exactly the hits that the plan names, with `Kit::end_hit`. The oldest hits are not always the right ones: a new hit replaces an older one with the same number anyway, so the plan keeps that one and ends a newer hit. If the kit ended the oldest hit there, one hit more would sound than the plan counts. In a test, such a block of bass drums cost 5% more than the plan said (by the table).
- `Kit::sounding_hits` gives the age, the number, and the kind of each hit for its `VoiceLoad`, and its choke group. The plan does not use the group yet. `Kit::is_ringing_down` tells whether the track calls `with_ring_down` (Section 4.3.5). `Voices::hit_loads` describes the hits of a `Voices` directly. A hit counts as held after the end of its note, and as leaving once a lower limit has ended it. Nothing but its test calls it yet.

```rust
pub fn plan<const TRACKS: usize>(tracks: &[TrackLoad<'_>; TRACKS], budget: Cycles) -> CorePlan<TRACKS>;
impl<const TRACKS: usize> CorePlan<TRACKS> {
    pub const fn tracks(&self) -> [TrackPlan; TRACKS];
    pub const fn cost(&self) -> Cycles;
}
impl TrackPlan {
    pub fn ends(self, voice: VoiceIndex) -> bool;
    pub fn skips(self, place: usize) -> bool;
}
impl<'a> TrackLoad<'a> {
    pub const fn new(sharing: Sharing, fixed: Cycles) -> Self;
    pub const fn with_ring_down(self) -> Self;
    pub const fn with_chokes(self) -> Self;
    pub const fn with_voices(self, voices: [Option<VoiceLoad>; VOICES]) -> Self;
    pub const fn with_notes(self, notes: &'a [NewNote]) -> Self;
}
impl VoiceLoad {
    pub const fn new(age: u32, number: NoteNumber, cost: Cycles, state: VoiceState) -> Self;
}
impl NewNote {
    pub const fn new(frame: Frame, number: NoteNumber, cost: VoiceCost) -> Self;
}
impl VoiceCost {
    pub const fn new(start: Cycles, running: Cycles) -> Self;
    pub const fn times(self, voices: u8) -> Self;
}
impl Budget {
    pub const fn new(limit: Cycles, reserve: Cycles) -> Self;
    pub fn cycles(self, pressure: Pressure) -> Cycles;
}
impl PressureState {
    pub const fn new() -> Self;
    pub const fn pressure(self) -> Pressure;
    pub fn finish_block(&mut self, spent: Cycles, planned: Cycles, budget: Budget);
}
```

One call plans one core. `VoiceCost::times` gives the cost of a note in unison. `fixed` holds the inserts, the channel, the modulation, and the tails and ring-downs that still sound, and on CPU1 one track also carries the mixer. The age of a voice counts frames. `Voices::age` returns it, also for the kit, and stops at the largest value after 27 hours, because the oldest voice would otherwise become the newest. Voices that are older than that count as equally old.

`just device-cost` runs the plan for two tracks with 4 voices each in the kernels `voice-plan`, in which something has to go, and `voice-plan-quiet`. One call and the step of the pressure take these cycles by the calibrated value, for each kind of instrument:

| New notes on each track | Something has to go |
| --- | --- |
| 0 | 8,000 to 8,900 |
| 1 | 8,700 to 14,800 |
| 4 | 11,500 to 20,800 |
| 16, the most that a track can start | 23,000 to 45,000 |

The higher figures are those of two kits, whose hits the plan has to add up exactly. If everything fits, only a quick sum runs, which is never too low and takes at most 2,000. If it exceeds the budget, the full decision runs, which can still find that everything fits. The cost of a plan is not in the budgets above. `Budget` therefore has a reserve, which has to hold the quick sum, together with the work of the other core. That is 20 on CPU0 and 38 on CPU1. The rest counts only when it is needed: the plan takes the cost of the exact sum and of the decision off the budget itself, by the constants `DECISION`, `DECISION_NOTE`, and `EXACT_SUM`. A block that the quick sum lets through therefore loses no voice to the plan. A block with a kit that fits by less than the exact sum, which takes 2.2 and 0.6 for each new note, can lose one. `CorePlan::cost` includes these cycles. By the call graph of the image, the plan uses 908 bytes of stack, of which 656 are the frame of the kernel function into which the compiler puts it.

What the user notices is a proposal too, like the division itself:

- The tracks form two pairs, and each pair shares a core. A note on one pair never takes a voice from the other pair, even if the other pair has voices to spare.
- The two tracks that cost the least are the pair on CPU0. A drum kit with the dearest hits costs more than the dearest synthesizer track, so kits go to CPU1 first. A track with a sampler and one with a synthesizer are a pair on CPU0, and so are two tracks with synthesizers if the song has two kits.
- In a song with one kit, one sampler, and two synthesizers, the sampler and one synthesizer are a pair, and the kit and the other synthesizer are the other one. A new drum hit can then end an old note of the second synthesizer, and never one of the first.
- The pair on CPU0 has about a third of the cycles of both cores, so its voices end first.
- The pairs stay the same while the song plays, because a track changes its core only while the audio is stopped (Section 14.1). A new instrument on a track therefore keeps the pair of that track until then.

#### Pressure

The engine has no clock, so the firmware measures the time of each unit of work. Each core has a `Pressure` of its own from 0 to 3, because only the voices of the late core help it. A level lowers the limit of that core by 10%, before the 3% and the reserve are taken off:

| Pressure | Limit of the core | Budget on CPU0 | Budget on CPU1 | Back to the level before, if no block took more than |
| --- | --- | --- | --- | --- |
| 0 | 100% | 340 | 682 | - |
| 1 | 90% | 304 | 610 | 95% |
| 2 | 80% | 268 | 538 | 85% |
| 3 | 70% | 232 | 466 | 75% |

All percentages are of the 371 and 742 thousand cycles of the core, and not of the whole block.

`PressureState` holds the pressure of one core:

- The pressure rises by 1 after a block that takes more than 100% of the limit, at most once per 8 blocks. A block that takes exactly the limit is not late. A lower threshold would be wrong. The budget fills up to 97% by design, so a correct plan would raise the pressure.
- It falls by 1 after one second of calm blocks. A block within the limit is calm if it took no more than the last column says, which lies 5% above the level. It is also calm if its plan exceeded the budget of the level, because the level then has nothing left to take away.
- The second case is needed because the last new note of each track always starts. Two synthesizers with all connections in use, and an EQ and a filter that move on each track, then take up to 79% of CPU0 at pressure 3, which is above the 75% of the table. Without this case, three late blocks at the start would leave such a song at pressure 3 for good, almost without voices.
- Every song within the limit comes back to pressure 0 from each level if its blocks take at most 9% more than their plans. A block of such a song is always calm: a plan within the budget of pressure 1 takes at most 95% of the limit with this error and the reserve, and the other levels have more room (calculated). A single spike then lowers the budget for one second for each level.
- A fixed threshold of 70% was rejected. A song that fills the budget of pressure 1 takes about 90% and would never come below it.
- A song that is late at one level and fits well at the next goes back and forth between the two. It then has about one late block in each second. If this happens on the unit, the time until the fall has to grow with each return.
- If the table is too low by more than 9%, a song can stay at a higher pressure although it would fit without it. Cache misses can cause such an error, and only the unit can show it (question 18 in Section 16). If the song gets thinner, the pressure falls.

A simulation started 700 random songs for two tracks on CPU0 at pressure 3 and played each one for 24 s. "Fits" counts the songs that are never late at pressure 0 with this error. The last column is the mean of the other songs in the last 12 s. This simulation also used 62 for the channel and the inserts of a track (measured on the host):

| Blocks take more than their plans | Fits | Of these, not back at pressure 0 | Late blocks per second in the songs that do not fit |
| --- | --- | --- | --- |
| 0% | 694 | 0 | 0.5 |
| 5% | 436 | 0 | 0.4 |
| 8% | 189 | 0 | 0.6 |
| 10% | 138 | 0 | 0.7 |
| 12% | 99 | 3, of which none at pressure 3 | 0.7 |
| 15% | 68 | 6, of which none at pressure 3 | 0.8 |

The songs of the review of this design were harder. Above 10%, 184 of 228 of them did not come back, with an earlier table in which a chop that replaces another one cost 62. With an error of 10%, the second case makes songs that do not fit go back and forth more often: 377 of 562 in place of 280, with 0.7 late blocks per second in place of 0.6. In return, no song that fits stays at a higher pressure with this error. Without the second case, 3 of 138 stayed at pressure 3, with a track that was silent all the time.

Inserts and modulators stay (OD-5). An earlier proposal lowered the number of voices of every track at once, down to 1. It was rejected because it thins out all tracks when one voice would be enough, and because it needs a second order.

If the pressure rises during ordinary songs, the table of costs is wrong. A block can still be late, and the interrupt then plays silence in its place (Section 6.1 of `docs/design/architecture.md`). The firmware still runs a late job, because a skipped one would lose note ends. If a job is lost, the firmware calls `release_all` for every track and loads all patches again, as Section 9 describes.

#### How Often It Acts

The table takes a block of each planned load with division A and pressure 0 in which every voice gives way to a new note. A test runs the real plan on these blocks, with the table of costs. Each track has two distortions and a filter, as in the kernels `song-*`. "Left" is what the budget leaves without a cut, with the cost of the exact sum. The table of costs is rounded up, so this is less than the sums in Section 5.6 of `docs/design/benchmark.md` leave. "Fewer voices" compares the voices at the end of the block with those of a block without a cut (calculated):

| Load | Left on CPU0 | Fewer voices | Left on CPU1 | Fewer voices |
| --- | --- | --- | --- | --- |
| `song-busy` with a usual patch | 15 | 0 of 5 | 36 | 0 of 8 |
| `song-busy` with every parameter moving | -33 | 2 of 5 | -51 | 2 of 8 |
| `song-breaks` | -52 | 3 of 5 | -99 | 3 of 8 |
| `song-slowest` | -116 | 5 of 8 | -99 | 3 of 8 |
| `song-synthesizers` | -116 | 5 of 8 | -4 | 1 of 8 |

The kernels `song-*` play the real tracks. The table of costs gives more than they take, except for two synthesizer tracks whose parameters all move, where the kernel takes 1% more. The sums take the notes that these kernels start (calculated from the table):

| Kernel | By the table, CPU0 | By the kernel, CPU0 | By the table, CPU1 | By the kernel, CPU1 |
| --- | --- | --- | --- | --- |
| `song-busy` | 325 | 281 | 635 | 555 |
| `song-slowest` | 456 | 461 | 764 | 667 |

One entry explains a part of the difference on CPU1. `MIXER` includes the EQ and the compressor of the master chain, which take 32 and which the engine does not have yet. The plan can therefore end voices in blocks that would fit by the kernels.

`song-busy` with a usual patch therefore loses no voice, even in the block in which a kit replaces its four dearest hits and all other voices start.

With 44% of a block for CPU0 in place of 40%, 36 more are left there. On CPU0, `song-busy` with every parameter moving then loses no voice, `song-breaks` 2, and `song-slowest` 4.

An ordinary song has fewer voices than `song-busy` and does not start all of them in one block, so the budget should stay silent there. The figures show that the margin is thin on both cores, and `song-busy` with a usual patch is the case that has to prove it. A test plays it for its whole length and fails if one voice ends early. The firmware counts each voice that ends for the budget, so real songs can show it too.

#### What It Cannot Solve

Stealing frees only voices. On CPU1, 230 for the mixer and 114 for the channels of two tracks with two distortions and a filter each are fixed, which is 46% of its limit. On CPU0, 114 are fixed, which is 31%. These costs also stay:

- The modulation. If all connections are used, two synthesizer tracks take 86 for it.
- A change of an insert, in which the old and the new one both run. The dearest one, from an EQ to a new one, takes 79 in one slot, against 44 after it (Section 8.1). A movement of the reverb decay also stays.
- The sequencer, whose cost on the unit is unknown, and cache misses.
- Dear inserts, such as several EQs on one track.

One new voice on each track, with all connections in use, brings CPU0 to 264 and, with two synthesizers there, CPU1 to 494. This exceeds the budgets of pressure 3 on both cores. The plan then starts these notes, ends every other voice, and exceeds the budget. If blocks are still late at that point, only a limit on the modules of a project or a longer control tick helps (OD-51).

### 10.2. Errors

No function of the audio path returns an error or panics. Each fault has a counter in `TrackReport`, which the firmware reads:

| Fault | Reaction |
| --- | --- |
| Note without a voice, or with an unknown chop or hit | The note does not sound. A note on a track without an instrument is silent and is not counted (proposal). |
| Patch change that `TrackModulation` refuses | It is skipped. The copies of the patch differ, so the firmware loads the whole patch. |
| Unknown module kind | The slot or the place of the instrument stays empty. The fault is counted once for each such module. |
| Sampler: the recording of a chop is missing, has the wrong format, or ends before the chop starts | The note is dropped, and the sounding chop goes on. If the recording disappears after `note_on`, the chop is silent. |
| Kit: missing recording, or `RecordingError` from a recording of the wrong format | The recording is silent for this note, and the tone of the hit plays on |
| Output block of a track with a sample that is not finite | The block becomes silent, and the instrument and the inserts start anew |

The check of the output block keeps a faulty track out of the delay and the reverb, whose lines would repeat the fault.

## 11. Memory

`Engine::new` and `Track::new` are `const`, so the engine lives in a static, and all modules start as `Empty`. An instrument may take 2,816 bytes, which is more than the largest frame that Section 11.1 allows, so a kit never lies on the stack as a whole. An empty kit is a constant. The function that changes the instrument copies it from flash into its place in the static, and no function takes or returns a kit by value. The kit then creates its voices one by one in their places as notes start. A synthesizer takes the same way: the function assigns a constant with `Synthesizer::EMPTY`, and `Synthesizer::follow` then finds the parameters in the patch.

The limits below divide the 32 KiB of a track (Section 7.1 of `docs/design/architecture.md`). They are proposals, and the crate checks them with `size_of` at compile time:

| Part | Limit in bytes | Basis |
| --- | --- | --- |
| `TrackModulation` | 6,144 | 5,732 with 4 voices (Section 6 of `docs/design/modulation.md`) |
| Two instruments | 5,632 | 2 x 2,816. The kit is the largest one, as described below. |
| Three insert slots, two states each | 1,536 | 6 x 256. The EQ, the largest kernel, has 204. |
| Output block with the send levels | 1,088 | 2 x 128 x 4, and 2 levels per tick |
| Parameter indices of the inserts and the channel, and report | 512 | 2 bytes for each number, up to the largest one of a module. An instrument holds its own indices. |
| Reserved for the delay lines of inserts | 9,216 | 768 stereo frames of 16 bits, or 17 ms, in each of 3 slots |
| Reserved for the delay lines of physical modelling | 8,192 | 1,024 samples of 16 bits for each of 4 voices (Section 4.6) |
| Reserve | 448 | |
| Total | 32,768 | |

These sizes were measured with `size_of` on a target with addresses of 32 bits:

| Type | Bytes |
| --- | --- |
| `Engine` | 49,572 |
| `Track` | 10,920, of the 15,360 that the limits allow without the reserved rows |
| `TrackModulation` | 5,732 |
| `Kit`, `Synthesizer`, `Sampler` | 2,556, 2,476, and 860 |
| `InsertSlot` | 488 |
| `TrackAudio` | 1,056 |
| `TrackReport`, `Channel` | 64 and 40 |
| `Mixer`, without the lines of the delay and the reverb | 5,892 |

A track has one instrument at present, so the second instrument of the table is still to come with step 15.

The largest parts of the kit are the last two ticks of its 4 voices, with 1,024 bytes, and the state of 4 hits, with 312 each. The largest model takes 256 bytes. A hit shares its memory between a model and the parts of a hybrid hit, because it never has both, and the noise shares the memory of the decoder. The kit needs no `ParameterTable`, because its parameters follow each other in the patch.

The last two ticks of the voices and the ring-down take 1,072 bytes of the synthesizer and 304 of the sampler (calculated).

No instrument needs more than 4 voices in `vave-mod`, because tails have none there.

Longer lines for physical modelling would take the reserve and most of the lines of the inserts. The two reserved rows can also share their memory, if a track with physical modelling may use fewer inserts with a delay line. The design of the first such effect decides.

The loops of Section 4.3.3 belong to no track.

The mixer has its kernels and five stereo blocks of 1,024 bytes: three in the sum and one in each send. For these, 6 KiB of the audio buffers suffice. The caller lends the lines of the delay and the reverb. The recordings stay in flash.

### 11.1. Stack

These limits are proposals. They hold for each core on which the engine runs:

- The engine uses at most 6 KiB of stack below its entry. This includes the functions of `vave-dsp`, `vave-mod`, and `vave-seq` that it calls.
- No function has a frame above 2 KiB.
- Large values are built in place, in the static that holds them. A function that returns a large value, or takes one by value, can put a copy into the frame of each function on the way.
- A function that builds a large value does not call the code that renders, because its frame would stay below all of it.

On CPU0 the engine shares the main stack with the main loop. Of its 16 KiB (Section 7.1 of `docs/design/architecture.md`), 1 KiB stays unused and the test build takes 2,908 bytes at most (Section 5 of `docs/design/device-toolchain.md`). With the 6 KiB of the engine, 6,308 bytes are left for the screen, the controls, and saving (calculated). `Save::step`, the deepest function of the project store, takes 3,808 of them (Section 9 of `docs/design/project-format.md`). On CPU1, a stack of 8 KiB would hold the 6 KiB, the 1 KiB that stays unused, and 1 KiB for the worker.

The limits leave room for what exists. These depths include every function below the named one (calculated from linked device images with the firmware profile):

| Function | Bytes |
| --- | --- |
| `Reverb::process` | 1,428 |
| `TrackModulation::tick` | 592 |
| `Synthesizer::render` | 668 |
| `Sampler::render` | 624 |
| `Kit::render`, the deepest of the three | 1,788 |
| The function of the kernel `synthesizer` that makes a synthesizer in its place | 112 |
| `Instrument::replace`, which starts a new instrument in its place | 164 |
| `ReverbSend::run` | 1,792 |
| `Track::render`, with the frame of the kernels `song-*`, into which the compiler puts it | 2,980, through `Kit::render` |

The largest frames of the engine in these songs are those of `Kit::render` with 1,492 bytes and `Track::render` with 1,192. All stay below 2 KiB.

`Synthesizer::new` returns the synthesizer by value, and a function that stores the result has a frame of 2,544 bytes, which is above the limit of 2 KiB. Only tests on the host use it. A track therefore starts from the constant `Synthesizer::EMPTY`, which then follows the patch. `Sampler::new` also returns by value, but `Instrument::replace` has a frame of only 116 bytes. Rust does not promise that a constant reaches its place without a copy, so a new compiler can change these figures.

`vave-dsp-check` uses up to 5,388 bytes (Section 5 of `docs/design/device-toolchain.md`). Its function `FullLoad::start_with` has a frame of 4,220 bytes, because it builds tracks and effects on the stack. The engine would exceed both limits if it started its modules that way.

No check measures the engine alone. `just check-device-stack-depth` covers its calls on CPU0 once the firmware contains it.

## 12. Host Tests

### 12.1. Simulation of the Fades

The length of the fade and the limit of the click test depend on this simulation. It is the module `fades` in the tests of `vave-dsp`, which uses the real kernels and the measure of the first table in Section 5.3.

1. Repeat the four measured fades with the window of Section 5.3, and match each value to within 1 dB.
2. Measure half a cosine over 256, 384, and 448 frames, in straight parts of 32 and of 64 frames, for sines of 40 and 55 Hz whose fade begins at 16 phases over half a turn. The worst phase can lie between the peak and the zero crossing. All of these have to meet the limit. Report sines of 110 and 200 Hz and the energy above 2 kHz as well, without a limit. The two higher tones lie so near to 500 Hz that a fade without a click also puts energy into the band.
3. Measure a release of 30, 40, 60, 80, and 100 ms with the envelope kernel for the same sines, and a crossfade between a sine and the same sine through a filter.
4. Set the fade length by the rule of Section 5.3, and the minimum of the release by the rule of Section 6. Both sections hold the results.

The provisional limit is -60 dB between 500 Hz and 2 kHz. It lies between the linear fade and the half cosine over 441 frames. No source shows that it is inaudible, so the owner listens to the chosen fade (question 1 in Section 16).

The click test of Section 12.2 cannot use this limit for every event, because the kernels do not meet it. Until the owner has listened, it uses these limits at the phases of step 2, or at 8 of them for a slot and a synthesizer, which leave 0.5 dB for the filter and the sum of the engine (proposal):

| Event | Limit for 40 and 55 Hz |
| --- | --- |
| Fade with `FadeOut`: a replaced chop, the end of a chop, a mute, and a change of the instrument | -54.5 dB |
| Crossfade of an insert slot, and a new output of `Filter`, with the filter of Section 5.3. Also a step of 1/128 of any parameter of an insert. | -48.5 dB |
| Release, and a takeover by a quieter note with a sustain level of 1 or a decay of at least 30 ms | -44.5 dB |
| Release while a chop already fades out before its end, or up to 64 frames before that fade | -43.5 dB |

A takeover with a shorter decay to a lower sustain level is not tested, because the corner of that decay belongs to the note. A linear fade over 32 frames gives -23.4 dB, so it fails both limits.

The release shortly before the end of a chop has the highest value of -43.9 dB, one tick after the fade has begun (measured in simulation). Both curves then act at once. The shortest release alone gives -45.0 dB. The engine does not prevent the case, so it has a limit of its own (proposal).

For the end of a chop whose pitch rises, the comparison with the sound that goes on does not work, because a jump of the pitch clicks by itself. The test then applies the measure to the sound that ends, with a limit of -54 dB (proposal). Section 4.2.3 holds the results. The limit holds only for the curves that the test plays. At a constant pitch of -24 semitones the end of a chop gives -50.5 dB in this measure, and with a vibrato of 12 semitones at 50 Hz up to -49.4 dB, depending on its phase (measured in simulation).

### 12.2. Tests of the Engine

The tests of whole tracks drive the engine with a real `Sequencer`, because only `vave-seq` can fill a `BlockOutput`. Live notes set the exact frame of each start and end. The tests of the kit pass each `NoteStart` to the kit themselves.

- Same output for any division: with constant parameters and without sweep, glide, and plans, a note that starts on any frame of a block gives the same bits as one that starts on frame 0, shifted by that number of frames. With free modulators, a whole sequence that is shifted by any number of ticks gives the same track output, shifted by as many ticks. The mix of four tracks with the delay does the same. The test of the mix leaves out the reverb, whose echoes move with the time since its start, and the modulators that belong to a track.
- Parts of a track: for random songs, a track gives the same bits as its modulation, instrument, slots, and channel, which a test joins by itself in the order of Section 3.2.
- Any split between the cores: every order of the 4 tracks, and every order of the delay and the reverb, gives the same bits. So does each of the 16 divisions of the tracks between two threads, with the sends on different threads and with copies of what passes between them.
- Tick length: the tests use `TICK_FRAMES` and no number, and pass with 32 and with 64 frames.
- Clicks: a loud tone of 40 to 55 Hz is replaced, except in the kit (Section 5.6), released, taken over by a note of another level, and muted, each at its peak and at its zero crossing, and its instrument and inserts are changed. The kit gives a sine. So does the sampler, from a recording of 3 bits that plays at 4 times its speed. The noise of the format then lies more than 10 dB below the limit, and a test checks that. The synthesizer gives a saw through its low-pass filter, and the test compares it with the same sound without the event. The new sound is silent or subtracted. The energy of the difference stays below the limits of Section 12.1 for the event, in the same measure. A linear fade over 32 frames has to fail this test.
- Replaced hits: `vave-dsp` holds the limits for the clicks and the thumps of the ring-down. In the engine, a replaced hit leaves the same bits as a `RingDown` that gets its last 64 samples, on any frame of a tick and at the edge of a block. One case is a hit that is replaced one tick after its start, after a loud one on the same voice. The clearing of the older buffer matters only there, and without it the output is wrong by up to 1.10 at full scale (measured in simulation).
- Voices: for random notes, no more than 4 hits, 4 synthesizer voices, and 1 chop sound beside the ring-down and the tail, a note does not cut the tail off, and the replaced voice is the one that Section 5.1 names. Of 5 hits in one frame, 4 sound, and the one that gives way is counted. A repeat of a hit always replaces it.
- No hanging sound: after `release_all`, each synthesizer and break voice falls to 0 by its release, and each hit by its two decays.
- Parts of a hit: with equal decays, a hit gives the same sound as the sum of both parts under one envelope, apart from rounding. A hit ends with the longer decay, and with `Decay` alone if it has neither a recording nor noise, apart from the ring-down.
- Plans: a synthesizer and a sampler carry out 6,400 random plans of two tracks, with random notes, limits, and unison. Each voice that the plan ends rings down or is taken over, each note that it leaves out is dropped, no note hangs, and no block costs more than its plan says, by the table of costs. The sum includes the ring-downs and tails of earlier blocks.
- Rules of a plan: the quieter one of two ended voices ends at once, and the louder one waits for the new note. A leaving voice waits only if the limit has room for it, also when the limit falls within the block. If the new note is dropped, the voice sounds on. The modulators of an ended voice start anew with the next note.
- Ends by a plan: a voice of the synthesizer that a plan ends stays below -37.5 dB in the measure of Section 5.3, also shortly after a takeover, and a chop below -49.5 dB. Voices that end together ring down like each one alone. A voice that ends in the block of its start rings down without the samples of the note before it, and a chop in its last fade from the gain of that fade.
- Noise: two notes of a hit give different noise, and two runs with the same project seed give the same bits.
- Plain rules: a second kit in the tests follows the rules of Sections 4.3 and 5 without any sharing of work. It has one kernel for each hit, which it drives with `set`, and one ring-down for each hit that ends. For random notes, settings, chokes, and recordings, and for each entry with settings that change in every tick, both kits give the same sound to within 0.5% of the peak, and drop the same notes.
- Ends of hits: each entry frees its voice when it has died away, below the levels that Section 4.3 names, and leaves no step. A recording ends its hit. A connection or a lane on a level keeps a silent hit, and one on another parameter does not.
- Choke: a hit ends every other sounding hit of its group and none outside it or on another track. A choked hit leaves the same bits as a replaced one, also if it has just started. At `Off`, nothing is choked.
- Glide: both curves start and end at the exact pitches, a changed time causes no jump, and a takeover during a glide goes on from the present pitch. For the stairs of a glide of 2 octaves in 20 ms, a listening test decides (question 3 in Section 16).
- Sampler: each chop starts at its exact sample, plays nothing from its end on at any speed and with any movement of the pitch, and falls silent at most one tick and the rounding of the fade before its end. A changed chop changes no other and no sounding one. Samples after the end change no bit of the output, and a chop gives the same bits as a recording that ends at the same sample. With `Follow tempo`, a recording lasts its bars to within 0.1% at 60, 120, and 180 BPM.
- Waveforms: each column holds the lowest and the highest of its samples, as the decoder plays them, from a whole break down to one sample for each column.
- Mixer: every combination of mute and solo gives the tracks that Section 8.2.1 names, on the master and in both sends. A turned level of the mix does not click, and the levels of both effects and the decay act after the first block. A send that is not finite is gone after the next tick. A throw raises only its own send, and both effects ring on after a mute and a solo. The delay repeats at each note length at 20, 120, 173, and 300 beats per minute, to within 2 frames, and a steady tempo leaves its time at rest.
- Inserts: each one gives the bits of its kernel while all its parameters jump, and the tests of `vave-dsp` compare the kernels with models of 64 bits. Silence stays exactly silent at any setting. No step of a knob clicks, apart from the opening of the gate, and no change from one insert to another does (Section 8.1).
- Output block: a block with a NaN or an infinity at any place becomes silent and is counted.
- Limiter: for random input up to the largest `f32`, with random changes of the mixer and of the tempo, every sample stays within the ceiling. `vave-dsp` tests the kernel with NaN and infinities.
- Changes: random patches, modules, and mixer changes in every block for 60 s keep the output finite and within the ceiling, and a refused change is counted. `just test-host` runs a short form, and `just test-host-long` the 60 s. After a change to another instrument, no note of the new one is lost, apart from those that Section 5 drops. After a `load` with the same instrument, no voice goes on, and each one that sounded ends.
- Overload, which the module `overload` passes: for random loads of two tracks with up to 10 voices and notes, the plan equals the best one that a plain model finds among all choices. The model has its own sums. The plan never exceeds the budget unless the last new note of each track does so alone, every loss is needed, a protected voice goes only if it does not fit beside newer protected ones, and the same input gives the same plan. The real `Voices` of each instrument, which carry out random plans, never cost more than the plan says by the table, with notes in every tick, unison, chokes, and changed limits. The same holds for the real `Kit` with 4 models, alone and mixed, with and without chokes. The kit ends exactly the hits that the plan names, and after each tick it reports the hits that sound, as a record of the test has them.
- Pressure, which exists too: one spike, a lasting overload, a song that fills each level, one that stays between two thresholds, and one that goes back and forth between two levels. From each level, random songs whose costs the table describes rightly come back to 0, also if their last new notes exceed the budget, and if their blocks take up to 9% more than planned.
- Overload, with the real parts: the plan keeps the budget while notes start in every tick, `song-busy` with a usual patch ends no voice, and a repeated hit in a kit that fits ends no voice of another track.
- Extremes (TEST-16, TEST-18): silence, all parameters at their ends, truncated recordings, and a step index above 88 cause no panic.

`vave-kernels` has kernels for each instrument and for a song on 4 tracks. The kernels `synthesizer`, `sampler`, and `kit-*` play 8 blocks and change no module. The kernel `inserts` runs three slots for 24 blocks with all six inserts and changes all slots at once. The kernels `insert-*` run one insert in one slot for the table of Section 10.1. The kernel `waveform` checks the columns of Section 4.2.5, and the kernel `mixer` the channels and the mixer (Section 8.2.3). The kernels `song-*` play the whole engine with the sequencer for 8 blocks, and no module changes in them (Section 5.6 of `docs/design/benchmark.md`). The kernel `sampler-tail` plays 8 blocks with chops that are longer than their tails. In `synthesizer-endings` with 16 blocks and `sampler-ending` with 12, a plan ends voices. The kernels `voice-plan` and `voice-plan-quiet` run the plan of Section 10.1. `just check-device-dsp` compares their digests with target code. The song is to replace the hand-made tracks of the full load in the benchmark. Until then, both exist.

### 12.3. Tests of the Noise Kernel

These tests belong to `vave-dsp`, beside those that Section 3.3 of `docs/design/benchmark.md` asks of every kernel. The limits are proposals.

- Splits: any split of a block gives the same bits.
- Seed: the same seed gives the same bits, and two seeds give different noise, also if they are neighbours or differ in one bit. Every seed gives noise, including 0.
- Reference: for three seeds and every whole semitone, the first 16 samples match known random words through a filter in `f64`, to 0.00002.
- DC offset: the mean over 10 s is at most 0.0001 of full scale, at both ends and in the middle of the brightness range.
- Level: over 10 s, the root mean square is within 0.1 dB of the target at every whole semitone from -32 to 32.
- Jumps: after a change, the noise goes on with the same random words and starts from the old sound. The mean level of no frame is more than 6.2 dB above the target after a jump from 32 to -32 semitones, and more than 0.8 dB after one from 12 to -12.
- Brightness: the energy above 3,000 Hz, as a share of all energy, rises with every step of 4 semitones from -32 to 32.

### 12.4. Tests of the Drum Models

These tests belong to `vave-dsp`, beside those that Section 3.3 of `docs/design/benchmark.md` asks of every kernel. The repository holds no recording, so no test compares a model with its original.

- Splits: any split gives the same bits, for each model and for the oscillators.
- Shorter forms: `SteadySine` stays within 0.00002 of `sine` for a tick up to 1,000 Hz, within 0.00005 up to 10,000 Hz, and within 0.0003 up to 20,000 Hz. `BandPass` and `HighPass` differ from `Filter` by at most the limits that the test gives for each cutoff and resonance, also while one of them moves. They stay finite after an extreme input and with parameters that jump, and then fall silent. The second sine of a snare runs on while nobody hears it. The FM pair stays within 0.00007 of its equation without modulation, and within 0.0085 at the deepest one.
- Presets: all 27 are in the list, 17 of the 808 and 10 of the 909. Each one has a name of its own of at most 12 characters, a peak within the full scale and not far below it, and an end.
- Settings: the output stays finite while all settings jump to random values, and a jump of level, pitch, and drive makes no step above 0.12 of full scale.
- Skipped conversions and parts: every setting but the hold of a kick and the spacing of a clap changes a hit that already sounds, so no changed value is taken for an old one. The noise of a click is the same after a pause in which its level is 0.
- Parts of a kick: it sounds at its frequency, starts its sweep at the set interval, has the slow part of the sweep, rises in a few frames, and falls by 60 dB in its decay after the hold. It ends where the amplifier of its machine cuts it off, but not before its click.
- Pitch: the presets of `Kick` end within 10% of the pitches of the machines.
- Parts of a snare: the sweep, the second sine, and the noise fall in their own times, and the noise ends at its cut. The strength of the even overtones matches the uneven clip.
- Parts of a metal hit: each band has its own decay and cut, and a share of the squares passes beside the bands of the cowbell.
- Parts of a clap: it has four bursts at its spacing, the last one falls 5 to 6 times as slowly, and the tail falls in its decay.
- Ends: a level of 0 for ten ticks ends no hit of a kick, a snare, a hat, a cymbal, or a cowbell. After its end, a kick without a click is exactly silent, and a snare stays below -80 dB.
- `level` includes the click of a kick. It never rises, except in a clap, and the next 512 frames reach at most 3 times its value plus 0.02.
- Oscillators: the loops have the frequencies of the machine, and the cowbell gets only two of them.

The tests of the kit in `vave-engine` cover what Section 4.3.2 states: a sounding hit keeps its model and its settings while `Sample` names another entry, its tone finishes its sweep, and `Pitch` moves each model.

## 13. Needed Changes in Other Crates

| Crate | Change | Reason |
| --- | --- | --- |
| `vave-dsp` | The fade-out of a stereo signal. `FadeOut` covers only a voice of one channel, and `Crossfade` needs two signals. | Sections 5.3, 8.2, and 9 |

### 13.1. Note Number of a Start

This part needs no change. `NoteStart::number` returns the number of the note, and Section 3.5 of `docs/design/sequencer.md` defines it. The engine uses it on breaks and drums only, to choose the chop or the hit.

On these tracks, `Place::NoteEffects` is empty, so the number is the played hit or chop, unchanged. A pitch that is stored as a scale degree counts from note 60 there and selects no hit, so the interface enters hits and chops as note numbers.

On breaks and drums, the engine adds (pitch in tenths of a cent - 1,000 x number) / 1,000 semitones to the parameter `Pitch`. This is the fine offset, because these tracks have no tuning.

## 14. Interface

No function here allocates, and the crate forbids unsafe code.

```rust
pub const SAMPLER_TRACKS: usize = 1;
pub const DRUM_TRACKS: usize = 2;
pub const SOUNDING_HITS: usize = 4;
pub const SYNTHESIZER_VOICES: usize = 4;
pub const DELAY_SAMPLES: usize = 44_108;
pub const PATCH_CHANGES: usize = 32;

pub enum Pressure { Zero, One, Two, Three }
pub struct MixerChange { number: u8, value: Norm }
#[non_exhaustive]
pub enum MixerError { UnknownParameter }
pub struct Lines<'a> {
    delay: &'a mut [i16; DELAY_SAMPLES],
    reverb: &'a mut [i16; Reverb::LINE_SAMPLES],
}

impl Engine {
    pub const fn new() -> Self;
    pub const fn split(&mut self) -> (&mut [Track; TRACKS], &mut Mixer);
}
impl Track {
    pub const fn new() -> Self;
    pub fn render(&mut self, input: &TrackInput<'_>);
    pub const fn audio(&self) -> &TrackAudio;
    pub const fn report(&self) -> &TrackReport;
}
impl<'a> TrackInput<'a> {
    pub const fn new(track: TrackIndex, events: &'a BlockOutput, recordings: &'a [Recording<'a>]) -> Self;
    pub const fn with_chops(self, chops: &'a Chops) -> Self;
    pub const fn with_loops(self, loops: Loops<'a>) -> Self;
    pub const fn with_patch(self, patch: &'a Patch) -> Self;
    pub const fn with_changes(self, changes: &'a [PatchChange]) -> Self;
    pub const fn with_shown(self, parameters: &'a [ParameterIndex]) -> Self;
}
impl Mixer {
    pub const fn new() -> Self;
    pub fn apply(&mut self, change: MixerChange) -> Result<(), MixerError>;
    pub const fn split(&mut self) -> (&mut Sum, &mut DelaySend, &mut ReverbSend, &mut Master);
    pub fn mix(&mut self, tracks: [&TrackAudio; TRACKS], performance: &Performance, events: &BlockOutput, lines: &mut Lines<'_>, output: &mut StereoBlock);
}
impl Performance {
    pub const NONE: Self;
    pub fn with_solo(self, track: TrackIndex, is_solo: bool) -> Self;
    pub fn with_delay_throw(self, track: TrackIndex, is_thrown: bool) -> Self;
    pub fn with_reverb_throw(self, track: TrackIndex, is_thrown: bool) -> Self;
}
impl Channel {
    pub fn new(patch: &Patch) -> Self;
    pub fn process(&mut self, modulation: &TrackModulation, tick: &mut TickAudio<'_>);
}
impl TrackAudio {
    pub const SILENT: Self;
    pub fn ticks_mut(&mut self) -> impl Iterator<Item = (TickIndex, TickAudio<'_>)>;
    pub const fn channels(&self) -> [&[f32]; 2];
    pub fn finish(&mut self, report: &mut TrackReport) -> bool;
}
impl TickAudio<'_> {
    pub const fn channels(&mut self) -> [&mut TickBuffer; 2];
    pub const fn set_sends(&mut self, sends: [f32; 2]);
}
impl StereoBlock {
    pub const SILENT: Self;
    pub const fn left(&self) -> &[f32; 128];
    pub const fn right(&self) -> &[f32; 128];
}
impl Sum {
    pub fn run(&mut self, tracks: [&TrackAudio; TRACKS], performance: &Performance);
    pub const fn dry(&self) -> &StereoBlock;
    pub const fn delay(&self) -> &StereoBlock;
    pub const fn reverb(&self) -> &StereoBlock;
}
impl DelaySend {
    pub fn run(&mut self, input: &StereoBlock, events: &BlockOutput, line: &mut [i16; DELAY_SAMPLES]);
    pub const fn output(&self) -> &StereoBlock;
}
impl ReverbSend {
    pub fn run(&mut self, input: &StereoBlock, line: &mut [i16; Reverb::LINE_SAMPLES]);
    pub const fn output(&self) -> &StereoBlock;
}
impl Master {
    pub fn run(&mut self, dry: &StereoBlock, delay: &StereoBlock, reverb: &StereoBlock, output: &mut StereoBlock);
}
impl MixerChange {
    pub const fn new(number: u8, value: Norm) -> Self;
}
impl<'a> Lines<'a> {
    pub const fn new(delay: &'a mut [i16; DELAY_SAMPLES], reverb: &'a mut [i16; Reverb::LINE_SAMPLES]) -> Self;
}
impl Pressure {
    pub const fn raised(self) -> Self;
    pub const fn lowered(self) -> Self;
}
impl<'a> Recording<'a> {
    pub fn new(format: SampleFormat, data: &'a [u8], sample_rate: f32, samples: u32, bars: u8) -> Result<Self, RecordingError>;
    pub fn render_three_bit(&self, decoder: &mut three_bit::Decoder, output: &mut [f32]) -> Result<(), RecordingError>;
    pub fn render_four_bit(&self, decoder: &mut decoder::Decoder, output: &mut [f32]) -> Result<(), RecordingError>;
    pub fn has_played(&self, decoder: &three_bit::Decoder) -> bool;
}
impl<'a> TickContext<'a> {
    pub const fn new(modulation: &'a TrackModulation, recordings: &'a [Recording<'a>], quarter_notes_per_frame: f32) -> Self;
    pub const fn with_loops(self, loops: Loops<'a>) -> Self;
}
impl InsertSlot {
    pub const fn new(index: InsertIndex) -> Self;
    pub fn process(&mut self, context: &TickContext<'_>, report: &mut TrackReport, left: &mut TickBuffer, right: &mut TickBuffer);
}
impl Kit {
    pub const fn new() -> Self;
    pub fn end_oldest_hit(&mut self, modulation: &mut TrackModulation) -> bool;
    pub fn end_hit(&mut self, voice: VoiceIndex, modulation: &mut TrackModulation);
    pub fn sounding_hits(&self) -> [Option<SoundingHit>; VOICES];
    pub const fn is_ringing_down(&self) -> bool;
}
pub fn model_descriptor(sample: u8, number: u8) -> Option<Descriptor>;
impl Sampler {
    pub fn new(patch: &Patch) -> Self;
    pub const fn chops_mut(&mut self) -> &mut Chops;
    pub fn is_silent(&self, start: NoteStart) -> bool;
    pub fn follow_plan(&mut self, plan: TrackPlan, modulation: &mut TrackModulation);
    pub fn voice_loads(&self, cost: Cycles) -> [Option<VoiceLoad>; VOICES];
    pub const fn has_tail(&self) -> bool;
    pub const fn is_ringing_down(&self) -> bool;
}
impl Chop {
    pub const MAX_RECORDINGS: u8 = 64;
    pub const MIN_SAMPLES: u32 = 256;
    pub const MAX_END: u32 = 0xff_ffff;
    pub const fn new(recording: u8, start: u32, end: u32) -> Result<Self, ChopError>;
}
pub enum ChopLength { Sixteenth, Eighth, Quarter }
impl Chops {
    pub const COUNT: usize = 16;
    pub const fn new() -> Self;
    pub fn get(&self, number: u8) -> Option<Chop>;
    pub fn set(&mut self, number: u8, chop: Option<Chop>) -> Result<(), ChopError>;
    pub fn divide(&mut self, recording: u8, source: &Recording<'_>, length: ChopLength) -> Result<(), ChopError>;
}
impl Column {
    pub const EMPTY: Self;
    pub const fn range(self) -> Option<(i8, i8)>;
}
impl Waveform {
    pub fn new(start: u32, end: u32, columns: &mut [Column]) -> Self;
    pub fn add_block(&mut self, recording: &Recording<'_>, columns: &mut [Column]) -> bool;
}
pub fn check_instruments(kinds: [Option<ModuleKind>; TRACKS]) -> Result<(), InstrumentLimit>;
```

- `TrackInput::with_chops` lends the chops of a sampler, and the caller does so in each block, as with the recordings (proposal). A track that starts its sampler anew, after a `load` or a faulty block, therefore has its chops again in the next block. The rejected alternative was a change of a single chop as an event, which a new sampler would have missed.
- `TrackInput::with_loops` lends the loops of Section 4.3.3 in each block.
- `Engine` has no function that checks the instruments. The caller has `check_instruments` for that (Section 9).
- `TrackAudio` and `StereoBlock` hold plain numbers, are `Clone`, and contain no reference. The firmware can therefore copy them through the mailbox with a check word (HW-6, HW-7), and the engine accepts the copy.
- `TrackAudio` holds the block after the channel and the two send levels for the end of each tick. It also suits the 4 USB tracks of OD-20. `finish` stores the peaks and checks the block (Section 10.2). It returns `false` for a block that it made silent, after which the track starts its instrument and its inserts anew.
- `Sum::run` writes three blocks: the sum for the master and the inputs of the two sends. `output` of a send holds its sound after its return level. The units take blocks and not each other, so the firmware can copy a block to the other core.
- `DelaySend::run` reads the tempo from the positions in `events`.
- `Lines` holds the longest delay of 44,100 frames and the 8 more samples that the kernel asks for. The caller fills both lines with zeros before the first block and lends the same memory each time.
- `Sampler`, `Chops`, and `Waveform` are described in Sections 4.2.2 to 4.2.5.
- `MixerChange` names a parameter by its number in Section 8.2. `Mixer::apply` returns `MixerError::UnknownParameter` for any other number and then changes nothing.
- `Pressure` has the levels 0 to 3 and is in the module `overload`, whose other types Section 10.1 describes. `raised` and `lowered` move it by one level and stop at the ends.
- `TrackReport` holds the counters of Section 10.2, the peak of each channel, and the values of up to 8 shown parameters. `record` raises the counter of a `Fault`, which stays at its largest value once it is full. The peaks are those of the last block.
- `SOUNDING_HITS` and `SYNTHESIZER_VOICES` are the constant `VOICES` of `vave-mod`, so the number 4 is stated once, there.
- `Recording::new` checks that the data consists of whole blocks of its format (Section 4.2.1), that the last stated sample lies in the last block, that every step index is at most 88, that the rate is above 0 and finite, and that there are 1 to 4 bars. It refuses a recording without samples and one with whole surplus blocks (proposal). The type `Samples` of each decoder reads the blocks, so that only the decoder knows their layout. `Recording::new` runs when a project or a sample set is loaded and not in the audio path.
- The last block can hold up to 504 surplus samples, because a block has a fixed size. `render_three_bit` and `render_four_bit` play silence in their place. They are the only way to the samples of a `Recording`, so no instrument needs code for the end (proposal). `has_played` tells the sampler that the recording has ended, so that its voice becomes free. Finding the end takes up to about 2,000 cycles more in the block in which a recording ends. All 8 hits of the two kits need them in one block only if their recordings end in the same block.

### 14.1. Units of Work

The engine offers eight units of work and does not decide which core runs them:

1. The 4 tracks, in any order and at the same time.
2. `Sum::run`, after all tracks.
3. `DelaySend::run` and `ReverbSend::run`, after the sum, in any order and at the same time.
4. `Master::run`, after both sends.

`Mixer::mix` runs the sum, both sends, and the master in order on one core. The firmware uses `Mixer::split` only for a division that gives a send to the other core.

Section 5.1 of `docs/design/benchmark.md` proposes the present division, with two tracks on each core. Another one changes only the firmware. A unit of work stays on its core while audio runs, because no source establishes the memory order between the cores (HW-7). A new division therefore needs a stop of the audio.

The rejected alternative was a division by voices, which balances better but needs an exchange between the cores within each tick.

### 14.2. Modules of the Crate

| Modules | Content |
| --- | --- |
| `counts`, `recording`, `report` | Limits, recordings, and the report |
| `chops`, `waveform` | The chops of the sampler, and the columns of a waveform for the screen |
| `tables` | The descriptors of Section 7 and of the mixer |
| `voices` | The choice of a voice, tails, and the frames that a voice stores |
| `context`, `note` | `TickContext` and `ParameterTable`, and the values and the pan of a note |
| `sampler`, `kit`, `synthesizer` | The instruments. The glide is a submodule of `synthesizer`. |
| `insert`, `slot` | The inserts, and the slot that holds two of them |
| `overload` | The plan under overload, the costs, and the pressure (Section 10.1) |
| `audio`, `channel` | The blocks that go to the mixer, and the last step of a track |
| `tempo` | The tempo that the positions of the blocks give |
| `track`, `mixer`, `engine` | The units of work and their owner. The enum `Instrument` is a submodule of `track`. |

The modules `chops`, `waveform`, `voices`, `context`, `note`, `sampler`, `kit`, `synthesizer`, `slot`, `overload`, `channel`, and `mixer` are public (proposal). The tests of the crate use its public interface and test each instrument before a track exists.

## 15. Order of Implementation

Each step is a change of its own that passes `just check`, is reviewed, and is merged before a step that depends on it starts. Steps that touch code for the device also pass `just check-device`. A step brings its own tests from Section 12 and updates the documents that it makes wrong.

| Step | Content | After step |
| --- | --- | --- |
| 1 | `vave-seq`: the note number in `NoteStart`, which exists (Section 13.1) | - |
| 2 | `vave-dsp`: one constant `TICK_FRAMES` for every kernel, which exists | - |
| 3 | `vave-mod`: 4 voices, with the cases of the benchmark, which exist | 2 |
| 4 | `vave-dsp`: the fade kernel, and the kernel `envelope` with the simulation of Section 12.1, which exist | 2 |
| 5 | `vave-dsp`: the kernel `limiter`, which exists | 2 |
| 6 | `vave-dsp`: `Filter::process_mono` and `StereoGain`, which exist | 2 |
| 7 | `vave-mod`: `TrackModulation::load`, and the indices of a place in one pass with `Patch::parameters`, which exist | 3 |
| 8 | `vave-engine`: `counts`, `recording`, `report`, the tables, and `voices` with tails, which exist. Also `context`, `note`, and empty modules for steps 9 to 11. `Pressure` came with the module `overload`, which needs only step 8. | 1, 3, 4 |
| 9 | Module `synthesizer`, with takeover, glide, and unison, which exists | 6, 7, 8 |
| 10 | Module `kit`, with the ring-down of `vave-dsp` and the drum models: their entries of `Sample`, the table of each model, and the shared oscillators, which exist | 6, 7, 8, 18, 19 |
| 11 | Modules `sampler`, `chops`, and `waveform`, which exist | 6, 7, 8 |
| 12 | Modules `insert` and `slot`, with the crossfade, which exist | 7, 8 |
| 13 | Modules `audio`, `channel`, and `mixer`, with sends and limiter, which exist | 5, 8 |
| 14 | Module `track`: the order of a tick, one instrument of each kind, the inserts, the channel, and the counters, which exist | 9 to 12 |
| 15 | Changes of modules and patches during playback, the calls of `overload`, and what a `load` does while a tail sounds (Section 9) | 14, complete |
| 16 | Module `engine`: the four tracks with the mixer, and the tests for any split, which exist | 13, 14 |
| 17 | `vave-kernels`: the kernels and their digests, which exist, a song that changes modules, and the engine as the full load of the benchmark | 15, 16 |
| 18 | `vave-dsp`: the kernel `noise`, with the tests of Section 12.3, which exists. It has a late number so that the others stay as they are. | 6 |
| 19 | `vave-dsp`: the module `drums` with the tests of Section 12.4, which exists | 6 |

These steps can run in parallel:

- Steps 1 and 2.
- Steps 3 to 6. Steps 4 to 6 add separate modules to `vave-dsp` and share only its `lib.rs`.
- Steps 9 to 13, which each own their files. The enum `Instrument` comes with step 14, so that steps 9 to 11 do not edit it at the same time. The next table lists the files of these three.
- Steps 15 and 16.
- Steps 18 and 19, after step 6, beside steps 3 to 5, 7 to 9, and 11 to 13. Only step 10 waits for them directly.

Steps 10 and 11 need no other source file, except the two modules beside the sampler, because `lib.rs` and the main file of the tests already declare their modules:

| Step | Source, in `crates/vave-engine/src/` | Tests, in `crates/vave-engine/tests/engine/` | Sections of this document |
| --- | --- | --- | --- |
| 9 | `synthesizer.rs`, `synthesizer/` | `synthesizer.rs`, `synthesizer/` | 4.4, 5.4, 5.5 |
| 10 | `kit.rs`, `kit/` | `kit.rs`, `kit/` | 4.3, 5.6 |
| 11 | `sampler.rs`, `sampler/`, `chops.rs`, `waveform.rs` | `sampler.rs`, `sampler/`, `chops.rs`, `waveforms.rs` | 4.2, 5.2 |

A step that finds a fault in a shared module fixes it in a change of its own, which is merged first. The documentation of the crate in `lib.rs` and Project Status of `AGENTS.md` say which instruments do not exist. Each step corrects these sentences last, after it has taken over `main`.

The longest chain is 2, 3, 7, one of 9 to 11, 14, 15, 17, with step 8 beside step 7.

## 16. Open Questions

Work does not wait for these questions, because each default applies until its question is answered.

Questions for the owner, which need listening or taste:

| Number | Question | Default |
| --- | --- | --- |
| 1 | Does the fade of a replaced chop sound free of clicks? Does the shortest release? | Half a cosine over 256 frames and a release of at least 30 ms. The simulation prefers 384 frames, and no release up to 100 ms meets its limit (Sections 5.3 and 6). |
| 2 | Do the names, ranges, lists, and defaults of Sections 7 and 8.2 suit the owner? After the first release, ranges are fixed, and lists can only grow at the end. | The tables as they are |
| 3 | Does a fast glide have audible stairs? | One pitch per tick |
| 4 | Which ceiling and which volume does the first audible build have? | A ceiling of -1 dBFS, and `Master level` at -20 dB |
| 8 | May a replaced chop end in the ring-down of Section 5.6, so that no chop is dropped for being too young? | Chops fade out as in Section 5.2 |
| 12 | Do drum hits sound better with noise shaping, as the breaks have it (Section 4.2.1)? | No shaping |
| 13 | Do drum hits sound good in 3 bits? | 4 bits |
| 16 | Does a chop click in the ring-down when the budget ends it for a note on another track (Section 10.1)? The ring-down misses the limit for a release with a low synthesizer voice, at -38.5 and -37.7 dB against -44.5 dB. The owner heard no click in it there, but has not heard it with a chop. | The ring-down, once the owner has heard it |
| 17 | Under overload, may a new note end only voices on the two tracks of its own core (Section 10.1)? The owner has been told this and has not confirmed it. | Yes |

Questions for a measurement or a later design:

| Number | Question | Default |
| --- | --- | --- |
| 5 | What do the creation of the kernels of new modules and an insert crossfade cost in the slowest block? Section 8.1 estimates the inserts. The instruments are open. | The design as it is, with the budget and the pressure of Section 10.1 |
| 6 | Does the decoder read flash directly, or from a RAM buffer that is filled ahead (question 4 in Section 5.2 of `docs/design/benchmark.md`)? A buffer changes `Recording` and its caller, and no other part. | Directly |
| 7 | How do recordings get onto the unit (question 5 in Section 10 of `docs/design/architecture.md`)? | The tests make their own recordings |
| 9 | Does the analogue output of the unit block a constant offset? No source of this project says so. | Nothing relies on it |
| 10 | Does the master need a filter that removes an offset ahead of the limiter? The answer to question 9 decides. | No filter |
| 19 | Do inserts of the same kind crossfade at a `load`? Without this, an EQ that gets 18 dB at the low shelf in one tick clicks at -22.6 dB under a tone that goes on (measured in simulation). With it, the block of the load takes 71 thousand cycles more in a trial with a distortion, a filter, and a distortion, and CPU0 has 24 left for this in `song-load` (Section 5.6 of `docs/design/benchmark.md`). At present, the voices of the track stop in the same tick, so no tone goes on. The question matters once step 15 of Section 15 lets them fade out. | No crossfade |
| 18 | How far does the time of a block on the unit lie above its plan, with cache misses and flash reads? Above 9%, the pressure can stay too high (Section 10.1). | The costs of the table, and the pressure as it is |

## 17. Security Considerations

The attacker supplies a crafted project or crafted samples. Neither may cause a panic, unbounded work, or an output above the ceiling. The update path and the hardware are out of scope.

- `vave-project` and the constructors of `vave-mod` and `vave-seq` check a project. `Recording::new` checks samples, and the decoder checks them again as it reads.
- The limits of Sections 5, 9, and 11 bound every loop. The engine reads every index with `get` or an iterator.
- The crate has no unsafe code and no build script, and depends only on `vave-dsp`, `vave-mod`, and `vave-seq`.

A valid project can still be as loud as the ceiling allows. The volume control of the unit covers this residual risk.

## 18. Operational Considerations

The crate has no Cargo features and supports the host and the device. Section 10 lists the failure modes with their recovery. The firmware shows the counters of `TrackReport`, because a dropped note is otherwise hard to tell from a wrong pattern.

## 19. References

- [AMIGO] Potenza DSP, product page of Amigo, read on 2026-12-25, <https://potenzadsp.com/plugins/amigo/>.
- [AMIGO-CDM] CDM, article on Amigo, March 2024, read on 2026-12-25, <https://cdm.link/2024/03/amigo-sampler-amiga-plugin/>.
- [IMA] IMA, "Recommended Practices for Enhancing Digital Audio Compatibility in Multimedia Systems", 1992-10-21, <http://www.cs.columbia.edu/~hgs/audio/dvi/IMA_ADPCM.pdf>.
- [LCG-WIKI] Wikipedia, "Linear congruential generator", read on 2026-12-23, <https://en.wikipedia.org/wiki/Linear_congruential_generator>. It gives the conditions after Hull and Dobell, "Random Number Generators", SIAM Review 4(3), 1962, whose text was not read.
- [MURMUR] Appleby, `src/MurmurHash3.cpp` of SMHasher, function `fmix32`, read on 2026-12-23, <https://github.com/aappleby/smhasher>.
- [NUMREC] Press, Teukolsky, Vetterling, Flannery, "Numerical Recipes in C", second edition, Cambridge University Press, 1992, Section 7.1, equation 7.1.6. Only the numbers are used, and no code.
- [TR-808] Roland, "TR-808 Service Notes", June 1981, text from a scan, read on 2026-12-24, <https://archive.org/stream/synthmanual-roland-tr-808-service-notes/rolandtr-808servicenotes_djvu.txt>.
- [TR-909] Roland, "TR-909 Service Notes", June 1984, text from a scan, read on 2026-12-24, <https://archive.org/stream/synth_Roland_TR-909_service_notes/Roland_TR-909_service_notes_djvu.txt>.
- [WERNER-BD] Werner, Abel, and Smith, "A Physically-Informed, Circuit-Bendable, Digital Model of the Roland TR-808 Bass Drum Circuit", DAFx-14, September 2014, <https://dafx14.fau.de/papers/dafx14_kurt_james_werner_a_physically_informed,_ci.pdf>.
- [WERNER-CY] Werner, Abel, and Smith, "The TR-808 Cymbal: a Physically-Informed, Circuit-Bendable, Digital Model", ICMC and SMC 2014, <https://zenodo.org/records/850891>.
