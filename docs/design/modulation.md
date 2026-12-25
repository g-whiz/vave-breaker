# Modulation

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-23 |
| Applies to | The portable crate `vave-mod`: parameters, modulators, connections, and automation curves |

## Abstract

Engines and effects declare their parameters in constant tables. The base value, the automation of a clip, the values of a note, and the modulators combine in one normalized range, and a curve then turns the result into hertz, decibels, or seconds. A track has 4 modulator slots, 32 connections, and 4 macros. Their cost is a count of instructions in the emulator with an estimate of the cycles, and a benchmark has to measure it.

## 1. Introduction

The owner decided on a fixed number of modulator slots per track (OD-14), a value per step with configurable interpolation (OD-15), three values per note (OD-16), and sound design depth before tracks and voices (OD-5). These decisions also shape the design:

- The value of a step replaces the base value (OD-42).
- A track has 4 modulators (OD-55), 32 connections, and 4 macros (OD-43).
- LFO, envelope, steps, and random come first. The envelope follower comes later, and it has to accept the signal of another track (OD-44).
- Each lane has a phantom step at the end of the clip (OD-41, Section 7).
- A project has one seed for all random values, which is frozen by default (OD-40).

Everything else here is a proposal. Section 3 of `docs/design/architecture.md` holds the decisions, and its Section 5 the proposals cited as PROP.

## 2. Terminology

Section 2 of `docs/design/architecture.md` defines block, control tick, modulator, and automation.

- module: An instrument engine, an insert, a note effect, a modulator, or the channel of a track. It declares parameters.
- normalized value: A parameter value from 0 to 1, before its curve is applied. The base value is the one that the user sets.
- slot: A place in a track that holds one modulator.
- source: What a connection reads: a slot, a macro, or a value of a note. It is unipolar (0 to 1) or bipolar (-1 to 1).
- connection: A source, a target parameter, an amount, and an optional second source that scales the amount.
- scope: Whether a value exists once per track or once per voice.
- lane: The automation of one parameter in one clip. A keyframe is a step of a lane that holds a value, and a segment lies between two keyframes.
- phantom step: The end of a lane, which has a setting and is never played (Section 7).

## 3. Parameters

A project names a parameter by its place in the track (instrument, insert, note effect, channel, or slot), the kind of the module there, and its number in that kind. Loading turns this identity into an index into the table of the track, which exists only in RAM.

Kinds and numbers are never reused. Projects store normalized values, so a new range or curve would change how they sound. Such a change takes a new parameter number, and `vave-project` converts the old value.

Each module kind has one constant table of descriptors in flash (Section 8), so a parameter costs RAM only for its values. A name has at most 12 ASCII characters. The table of a channel starts with the macros. The scope of a modulator's parameters is that of its slot.

The field `access` is `Modulated` by default. It is `AutomatedOnly` for macros and for choices such as a filter type, which a modulator would switch many times per second, and `Fixed` for settings that rebuild state.

A parameter that joins a module after projects with the module exist gets the mark `added_later`. A save then leaves its default out, so an older firmware still opens the project (Section 8 of `docs/design/project-format.md`).

| Curve of the normalized value x | Value | Use |
| --- | --- | --- |
| `Linear` | min + (max - min) x | Pan, pitch offset in semitones |
| `Exponential` | min 2^(octaves x) | Frequency, rate |
| `Decibels` | 2^(d / 6.0206) with d = min + (max - min) x, and 0 at x = 0 | Gain |
| `Square` | max x^2 | Times that start at 0 |
| `Choices` | Entry floor(x n) of n names, at most the last | Types, note divisions |

With `Exponential`, a modulator moves a cutoff by the same musical interval at every base value. The function `exp2` of `vave-dsp` computes the powers of two for this curve and for `Decibels`.

## 4. Combining Values

Evaluation uses `f32` (PROP-7). Stored values are integers, which are smaller and have no NaN. `Norm` is a `u16` from 0 to 32,768 for 0 to 1, or 0.37 cents per step over 10 octaves, and `Amount` is an `i16` from -16,384 to 16,384 for -1 to 1.

At each control tick, `vave-mod` computes each active target in this order:

1. Start with the base value b.
2. If a lane is active, take its value v in place of b.
3. For each connection that runs once per track, in the order of the table, add amount x source, or amount x source x scaling source.
4. For a voice, add the note value, if the note has one for this parameter. Then add the connections that run per voice, in the order of the table.
5. Limit the sum to the range from 0 to 1, then apply the curve.

Only step 5 limits, so one modulator can bring back a value that another has pushed out of the range. The fixed order gives the same rounding on every run. All voices share the result of step 3, so a connection that no voice changes is computed once.

The limit in step 5 gives 0 for a NaN. It compares the sum with 0 and 1, because `f32::clamp` returns a NaN for a NaN. The stored types cannot hold a NaN, but the pitch of a note is an `f32`. Key tracking therefore counts a NaN as 0.

The three note values of OD-16 enter in step 4 without a connection. An instrument marks at most one parameter for each of them in its descriptor table. A value that it does not mark stays out of the sum.

| Note value | Term |
| --- | --- |
| Level, from 0 to 1 | level - 1, so a full level leaves the parameter as it is, and a level of 0 brings it to 0 |
| Pan, from -1 to 1 | pan |
| Engine parameter, from -1 to 1 | The value |

A drum kit marks one parameter for all hits, because an entry for each of 8 hits would multiply the targets. Its engine applies the value to the hit that the voice plays.

A connection runs per voice if its source and its target both do. A voice source may also drive a track target, such as an insert, because OD-14 allows any target. The target then follows the voice that started last and keeps its last value when that voice ends.

`vave-mod` computes sources for the end of the tick, and the engine moves audio-rate parameters there with a `Ramp` of `vave-dsp` over one control tick (PROP-2). A new voice sets its ramps with a length of 0. `Choices` are not ramped.

## 5. Modulators

| Source in the first version | Scope and range | Parameters or meaning |
| --- | --- | --- |
| LFO | Slot, bipolar | Shape (sine, triangle, saw, square), rate or note division, phase, skew, fade-in, restart |
| Envelope | Slot, unipolar | Attack, hold, decay, sustain, release, bend |
| Steps | Slot, bipolar | Up to 16 values, length, rate or note division, slew, restart |
| Random | Slot, bipolar | Rate or note division, slew, repeat length, restart |
| Macros 1 to 4 | Track, unipolar | Parameters of the channel |
| Note level, or velocity | Voice, unipolar | The per-note level |
| Key tracking | Voice, bipolar | (pitch - 60) / 60 in semitones after tuning, limited |
| Note random | Voice, bipolar | One value per note |

Only the first four take a slot, and the user sets the scope of each slot to track or voice. The envelope bends each stage with w(t) = t / (t + k (1 - t)), where k > 0 and k = 1 is a straight line. The amplitude envelope belongs to `vave-engine`, because it follows the frame offset of a note.

- A free modulator has a rate from 0.01 to 40 Hz. At 40 Hz, a cycle still has 34 control ticks.
- A synchronized modulator takes its phase from the song position, so it cannot drift. It also goes on while playback is stopped.
- An LFO, steps, and random restart with each note, with the clip, or never. A slot per voice that restarts with the clip or never gives every voice the phase of the track, so a new note joins the others.
- An envelope always starts with a note and is released with it, because its stages need both events. In a voice that still sounds, it starts from its current level, and otherwise from 0. An envelope of the track follows the voice that started last.
- The slew is the part of a step in which the value moves from the previous step to the new one, so it follows the rate.

An envelope follower, which follows the loudness of a signal, comes in a later version. Its input can be another track, for sidechaining (OD-44). It is one tick late, because it needs rendered audio, and a follower of another track also depends on the order in which the tracks are rendered.

Later versions can also add these modulators of Bitwig Studio [BITWIG-MOD]: Segments, Curves, ParSeq-8, the attack-hold-decay envelope on release, 4-Stage, Note Counter, Sample and Hold, Quantize, Math, and Expressions for key pressure. An LFO with a scaling source covers Vibrato, and Audio Rate is left out, because control ticks give only 1,379 values per second.

The modulators have these parameters. Projects store the place of a value in its range or list, so after the first release a range can never change (Section 3), and a list can only get new entries at its end. All of them are proposals, and question 3 in Section 11 asks the owner about them.

| Parameter | Range or list | Default |
| --- | --- | --- |
| Rate | `Exponential`, 0.01 to 40 Hz | 1 Hz |
| Division | Free, 1/32, 1/16T, 1/16, 1/8T, 1/8, 1/4T, 1/4, 1/2T, 1/2, 1/1, 2/1, 4/1. T is a triplet, and Free uses the rate. | Free |
| Restart | Note, Clip, Never | Note |
| Shape of the LFO | Sine, Triangle, Saw, Square | Sine |
| Phase of the LFO | 0 to 100% of a cycle | 0% |
| Skew of the LFO | 1 to 99% of a cycle for the first half of the wave | 50% |
| Fade-in of the LFO | `Square`, 0 to 10 s | 0 s |
| Attack, hold | `Square`, 0 to 10 s | 10 ms, 0 s |
| Decay, release | `Square`, 0 to 10 s | 0.4 s |
| Sustain | 0 to 100% | 50% |
| Bend | `Exponential`, k from 1/16 to 16 | 1 |
| Length of the steps | 1 to 16 | 16 |
| Repeat length of random | Off, 1 to 16 | Off |
| Slew of steps and random | 0 to 100% of a step | 0% |

A modulator can modulate another one, as in Bitwig Studio [BITWIG-UMS]. Slots run in ascending order, and a slot can drive or scale a connection to a parameter of another slot only if that slot has a higher number. No loop can exist then, and one pass per tick is enough. A connection against this rule returns an error.

Each random value is a 32-bit integer hash of the project's stored seed, the number of the track, the slot, the count of the note, and the index of the random step. While the seed is frozen, each start of playback therefore gives the same values (OD-40), and the tracks and slots differ from each other. `vave-mod` does not choose the seed. It receives the seed with the number of the track.

- `vave-seq` gives each note its count. For a note of a clip, it makes the count from the clip, the pass, the step, the pitch, and the number of the repeat, so live notes never change the random values of a clip. Live notes have a counter of their own.
- The count of the note is 0 for a slot that does not restart with each note, because its values would otherwise jump with every note.
- A free slot that never restarts goes on from its last step instead of repeating its values.
- A repeat length r replaces the index i by i mod r, which gives a looping pattern.

The function `hash` is public, because `vave-seq` uses it for its own repeatable values. It never changes after its first release, because a change would alter stored projects.

While playback is stopped, synchronized modulators get a free-running position, which starts from the song position and goes on at the current tempo. A stop is therefore no jump. A start, a continuation, or any other change of the position is one.

A jump takes no time. These rules keep the phases of synchronized modulators defined:

- A voice that sounds during a jump keeps the phase of the modulators that restart with its note, and a note that starts at the jump starts them at 0.
- The start of a clip carries the position of its first step. After a jump into the middle of a clip, a modulator that restarts with the clip has the phase that it would have if the clip had played from there. A free one starts its cycle at the jump.
- A new pass of a clip is not a start, so a modulator that restarts with the clip goes on.
- A modulator that never restarts follows the song position and jumps with it.

## 6. Counts and Cost

| Item per track | Count | Basis |
| --- | --- | --- |
| Slots | 4, each of them once per track or once per voice | OD-55. That every slot may run per voice is a proposal. |
| Connections | 32, of which 16 per voice | OD-43. The part per voice is a proposal. |
| Parameters | 240 | Instrument 128 (16 for each of 8 drum hits), inserts 3 x 12, note effects 36, channel 8, slots 4 x 8 |
| Active targets | 35, of which 19 per voice | One for each connection and each of the 3 note values. Per voice, the 16 connections and the 3 note values. A parameter that only a lane moves is no target. |
| Active lanes | At most 8 | Assumption |
| Voices | At most 4 | A drum track uses 4 (OD-50) and a sampler track 1, because a chop that fades out reads no parameters. A synthesizer uses at most 4 by the proposal in Section 4.4 of `docs/design/engine.md`. Question 4 in Section 10 of `docs/design/architecture.md` asks the owner about it. |

The module `counts` of `vave-mod` holds every count as a constant. The length of a control tick is the constant `TICK_FRAMES` of `vave-dsp`, because the ramps of that crate also last one tick. Another number of macros or steps also needs their names in the tables of the channel and of the modulators, and the build fails until they match.

The sizes in this table are those that the pinned compiler gives for the device:

| Memory per track | Arithmetic | Bytes |
| --- | --- | --- |
| Base values, values after the curve, map to targets | 240 x (2 + 4 + 1) | 1,680 |
| Values per voice | 19 x 4 x 4 | 304 |
| Step values, slots, connections, lanes, segments | 4 x (32 + 2) + 32 x 8 + 8 x (4 + 16) | 552 |
| Active targets with their curves, starts, and first connections, targets per voice, other connections, prepared lanes | 35 x 32 + 19 x 32 + 32 x 8 + 8 x 20 | 2,144 |
| Modulator state per voice, prepared slots with the state of the track | 4 x 4 x 16 + 4 x 56 | 480 |
| Source values of the track, source and note values of 4 voices | 16 x 4 + 19 x 4 x 4 | 368 |
| Modules, starts of notes, lists of targets, places of the voices, times, and the seed | 40 + 4 x 12 + 72 + 8 + 36 | 204 |
| `TrackModulation` | 17% of the 32 KiB of a track | 5,732 |
| Ramps of the engine for the values per voice | 19 x 4 x 12 | 912 |
| Total | 20% of the 32 KiB of a track | 6,644 |

The ramps belong to `vave-engine` and are not part of `TrackModulation`, but they use the same 32 KiB. The table leaves out the ramps for the parameters of the inserts and the channel, because their number is known only with those effects.

The `Patch` of CPU0 takes 944 more bytes per track, in the memory of the open project. A `TrackModulation` belongs in a static. A function that creates one at run time also puts temporary copies of its parts on the stack, and a single copy already exceeds the largest frame that Section 11.1 of `docs/design/engine.md` allows.

The figures below are counted instructions and not measured cycles. They come from the image `vave-dsp-check` with the whole image at `opt-level = "s"`, which `just device-cost` runs in the emulator of `docs/design/device-toolchain.md` one instruction at a time.

Each figure is a quarter of the slowest block, which has 4 ticks. The differences between the kernels with different numbers of an item give its count.

When the patch changes, the next tick prepares the targets and connections, so an ordinary tick looks up nothing. A change of lanes prepares only the lanes, because a scene can change them on all tracks at once. The common phase is that of a slot per voice, which goes on once for all voices. A target that differs between voices also has a value for the track, which the screen shows.

The voices that sound have the first places in every table. A tick therefore chooses the kind of a modulator, a connection, or a curve once for all voices and not once for each.

A tick leaves out work whose inputs have not changed:

- The settings of a modulator, such as its step per tick, are computed again only after one of its parameters has moved.
- The value of a parameter that only a note moves is computed again only after a note has started or the base value or the lane has moved.
- The macros are read again only after one of them has moved.

This saves nothing in a tick in which all of these inputs move. The figures for the modulators hold for parameters that do not move.

| Item, per tick | Instructions, once per track | Instructions, per voice |
| --- | --- | --- |
| LFO, envelope, steps, random | 200, 159, 161, 200 | 73, 55, 37, 66 |
| Common phase of a slot per voice, for the same four | 149, 130, 149, 149 | None |
| Connection without a scaling source | 11 | 10 |
| Target with the curve `Linear` | 19 | 10 |
| Target with the curve `Exponential` | 52 | 44 |
| `Smooth` lane to a parameter that only it moves | 70 | None |
| Track without any of these | 217 | None |

The figures per voice are averages over 4 voices.

A full track uses all 4 slots with one of each modulator, all per voice, all 32 connections, 35 targets, and 8 `Smooth` lanes to other parameters, with four curves in turn:

| Work | Instructions |
| --- | --- |
| Full track without voices, per tick | 2,115 |
| Each voice of it, per tick, as an average over 4 voices | 823 |
| 4 full tracks with 13 voices (2 x 4 drum, 1 break, 4 synthesizer), as in the full load, per tick | 19,707 |
| The same for the 4 ticks of a block | 78,829 |
| First tick of a full track with 4 voices after a change to modules, slots, or connections | 37,302 |
| `load` of a full patch and the start of 4 notes, with the first tick after them | 61,802 |
| New clip with 8 other lanes and segments on one track, in addition to the tick | 8,444 |

A track with fewer than 4 voices takes more than 823 instructions for each of them, because the voices share the start of each loop (inferred). In the full load it is 865 (calculated).

Room for more voices would cost memory and almost no time. A trial with room for 8 took the same time as one with room for 4 in a track on which 4 sound, because a silent voice costs nothing.

An instruction takes 2.3 cycles on average, because calls, branches, and loads are expensive. The calibrated estimate, whose error and limits are in Section 5.5 of `docs/design/benchmark.md`, gives 184,000 cycles per block for the full load. That is 20% of a block at 320 MHz and 25% of the budget of PROP-5. Cache misses add to it. With `opt-level = 3` for the sound engine, as in the firmware, the estimate is 163,000 cycles.

In a trial that left out no work, the same load with one more voice took 227,000 to 262,000 cycles at `"s"` and 184,000 to 213,000 at 3 by the low and the high value. These figures are the ones to plan with, because connections and lanes may move the parameters of every slot.

The M4 benchmark must measure the cost of each modulator type, a connection, an exponential target, and the first tick after a change on CPU1. It must also measure the slowest block at full load with all notes starting in one tick, with the code in RAM and in flash, because one cache miss takes about 413 cycles (calculated from 1.29 us in Section 4.2 of `docs/research/hardware.md`).

The estimate says that the load does not fit. If a measurement on the unit confirms it, a tick of 64 frames comes first (OD-51), which should halve the cost. One drum track instead of two comes second (OD-52), fewer voices come third, and fewer slots last (OD-5).

## 7. Automation Curves

A lane has one interpolation (PROP-10), and a step may have no value. Between keyframe a and the next keyframe b, t runs from 0 to 1. Hold gives a, Linear gives a + (b - a) t, and Smooth gives a + (b - a) t^2 (3 - 2t), which never leaves the range between a and b. `Choices` allow only Hold.

A keyframe lies at the start of its step, so a held value changes together with a note without micro-timing. `vave-seq` sends a segment in the tick that contains its first keyframe, before the events of that tick. The phase of the segment belongs to the end of the tick, so that tick already gives the new value, and a note that starts in it hears it.

Each lane has one phantom step at the end of the clip (OD-41), which is never played. The user chooses what it does. In a clip of L steps, p is the last keyframe and q the first:

| Phantom step | From p to the end of the clip | From the start of the next pass to q |
| --- | --- | --- |
| Wrap (default) | The first L - p steps of a segment from p to q, which lasts L - p + q steps | The rest of that segment |
| Hold | The value of p | The value of q |
| Own value | A segment from p to the own value, which ends exactly at the end of the clip | The value of q |

With Hold and an own value, the lane jumps at the end of the clip. The tick that contains the end already gives the value of the next pass, and the ramp of one tick is the only transition.

The steps before q in the first pass play as in every other pass, so all passes sound the same. A lane with one keyframe is constant, unless the phantom step has an own value.

`vave-seq` builds the segments, because the tempo moves the times of its keyframes. It uses `Segment::new`, which takes any two values and any phase, and so expresses all three phantom steps. The function `Segment::in_clip` covers only Wrap in a clip whose steps have equal lengths.

A segment knows the tempo only as its increment. After a change of tempo, `vave-seq` therefore sends each active segment again, with the same two keyframes, the phase at the end of the tick, and the new increment. The value then goes on without a step and reaches the second keyframe on time.

A `Linear` segment may instead start again from the present value, but a `Smooth` one would change its shape.

At a change of clip, the new lanes start at their own position. A parameter without a lane in the new clip returns to its base value, as all do when playback stops, and the ramp of one tick is the only transition. An edit of the base value under a lane is stored and heard when the lane ends.

## 8. Interfaces

No function allocates or panics, the crate forbids unsafe code, and each index is a newtype with a checked constructor. The API documentation describes every item. These are the main ones:

```rust
impl Descriptor {
    pub const fn new(number: u8, name: &'static str, unit: Unit, curve: Curve, default: Norm) -> Self;
    pub const fn per_voice(self) -> Self;
    pub const fn with_note_value(self, value: NoteValue) -> Self;
    pub const fn with_access(self, access: Access) -> Self;
}
impl ModuleDescriptor {
    pub const fn new(kind: ModuleKind, parameters: &'static [Descriptor]) -> Result<Self, DescriptorError>;
    pub const fn declare(kind: ModuleKind, parameters: &'static [Descriptor]) -> Self;
}
impl Patch {
    pub fn apply(&mut self, change: &PatchChange) -> Result<(), PatchError>;
    pub fn parameter(&self, place: Place, number: u8) -> Option<ParameterIndex>;
    pub fn parameters(&self, place: Place) -> impl Iterator<Item = (&'static Descriptor, ParameterIndex)> + use<>;
}
impl TrackModulation {
    pub fn apply(&mut self, change: &PatchChange) -> Result<(), PatchError>;
    pub fn load(&mut self, patch: &Patch);
    pub fn note_on(&mut self, voice: VoiceIndex, note: &NoteValues);
    pub fn note_off(&mut self, voice: VoiceIndex);
    pub fn end_voice(&mut self, voice: VoiceIndex);
    pub fn set_position(&mut self, position: SongPosition);
    pub fn start_clip(&mut self, origin: SongPosition);
    pub fn set_segment(&mut self, lane: LaneIndex, segment: Option<Segment>);
    pub fn tick(&mut self, position: SongPosition);
    pub fn track_value(&self, parameter: ParameterIndex) -> f32;
    pub fn track_values<const COUNT: usize>(&self, first: ParameterIndex) -> Option<&[f32; COUNT]>;
    pub fn modulation(&self, parameter: ParameterIndex) -> f32;
    pub fn voice_value(&self, parameter: ParameterIndex, voice: VoiceIndex) -> f32;
    pub fn next_choice(&self, parameter: ParameterIndex) -> Option<u8>;
}
pub fn hash(seed: u32, words: &[u32]) -> u32;
```

- `vave-seq` holds the lanes. It sends a `Segment` (both values, interpolation, phase, and increment, in 16 bytes) at each keyframe, and the song position for each tick, which goes on while playback is stopped (Section 5).
- It reports each start of a clip with the position of its first step, and it announces each jump with `set_position` before the events of the tick. Start, Continue, and the first position of a new track are jumps too.
- `declare` is for constants and statics, where an invalid table is a compile error. `vave-engine` declares descriptors that way, chooses voices, calls `tick`, reads the values, and sets its ramps. It ends a voice that has become silent, because only the engine knows when that is.
- `vave-project` stores identities, `Norm`, `Amount`, slots, connections, and the seed, and builds a `Patch` only through checked functions.
- The screen reads names, units, and values as text. CPU1 returns the effective values of up to 8 shown parameters per block.

CPU0 owns the `Patch`, and changing a module removes the connections and lanes to its parameters. Emptying a slot also removes the connections that read it. CPU1 runs `TrackModulation`, which holds a copy of the `Patch` and applies the same changes in the same order, so both reach the same state. CPU1 receives them as events in the job of a block (Section 6.1 of `docs/design/architecture.md`).

`load` replaces the whole copy, for a new project or another sound. The track then goes on as a new one that got the same patch through single changes. Only the song position and the start of the clip stay, because the clip plays on. The segments are gone, so the firmware also calls `Sequencer::resend_lanes`, as Section 10 of `docs/design/sequencer.md` describes.

Note effects run on CPU0, which knows their base values and lanes. CPU1 therefore returns only the sum of their modulation (`modulation`) with the finished block, and `vave-seq` combines it with its own values. This sum is at least one block old. That is a proposed answer to question 11 in Section 10 of `docs/design/architecture.md`.

## 9. Host Tests

- Descriptor tables have unique numbers and valid names. Curves are monotonic, and their ends are exact to a relative error of 0.00001, or 0.02 cents.
- For random patches, the sum before the limit differs from an `f64` reference by at most 0.0001, and all values are finite and in range. A NaN or an infinity at any input of the sum gives a value from 0 to 1.
- `connect` accepts exactly the ascending pairs of slots, and no sequence of random edits creates a loop.
- A free LFO keeps its rate to 0.01%. The test runs for 100,000 ticks, about 73 s, because the step per tick is constant and a longer run has the same relative error. A synchronized one matches the song position.
- A lane meets each keyframe to 1/32,768. For random keyframes, it stays between its neighbours, and the end of a pass joins the next one.
- A keyframe inside a tick takes effect in that tick. A change of tempo in the middle of a segment gives no step, and the segment ends on time.
- A lane can wrap around, hold its last value, or reach a value of its own at the end of the clip, also with keyframes inside ticks.
- After `load`, a track that has played gives the same bits as a new one with the same patch, position, and start of the clip.
- A value is the limited sum of the base value and `modulation`.
- Notes and clips that start at a jump, and voices that sound during one, have the phases that Section 5 states.
- The same patch, seed, and events give the same bits in two runs and for any voice allocation in which each note takes an idle voice. `vave-dsp-check` compares the host with target code.

## 10. Modules of the Crate

| Modules | Content |
| --- | --- |
| `counts`, `number`, `place`, `descriptor` | Counts, number types, indices, the places of a track, and descriptors |
| `curve`, `sum` | The curves, and the sum with its limit |
| `cycles`, `hash`, `modulator` | Phases, random values, and the four modulators with their tables and settings |
| `segment` | Interpolation and keyframes |
| `patch` | The `Patch`, its changes, and the rules for connections |
| `source`, `targets`, `voice`, `track` | The values of all sources, the prepared targets and connections, the voices, and `TrackModulation` |

`cycles` and `hash` multiply 32-bit words only, because of the fault of 64-bit multiplies (Section 9 of `docs/design/device-toolchain.md`).

## 11. Open Questions

1. Is a ramp of 32 frames free of clicks for a level (listening test), and how many active lanes does a clip need (design of `vave-seq`)?
2. Does the per-note level suit every engine as a term of the sum, or does an engine apply it as a gain factor and leave it unmarked? Section 4.5 of `docs/design/engine.md` proposes that every instrument applies it as a gain factor and leaves it unmarked.
3. Do the ranges, lists, and defaults of the modulators in Section 5 suit the owner? After the first release, ranges are fixed, and lists can only grow at the end. (Owner)

## 12. Security Considerations

The attacker supplies a crafted project. It must not cause a panic, a non-finite value, or unbounded work. The update path and the hardware are out of scope.

- `vave-project` checks lengths, versions, and checksums. The constructors of `vave-mod` check every value, index, identity, and the slot order, and an unknown identity is an error.
- The counts of Section 6 bound every loop. The sum in Section 4 has at most 33 terms after the base value or the lane, each from -1 to 1, and the limit turns a NaN into 0.
- The crate has no unsafe code and no build script, and depends only on `vave-dsp`.

A valid project can still set extreme values. RT-9 of `docs/rust-coding-standards.md` and the limiter of the master chain cover this residual risk.

## 13. Operational Considerations

The crate has no Cargo features and supports the host and the device. A refused connection leaves the patch unchanged, and the screen shows the reason. A project with an unknown parameter is not loaded. Under overload, the engine drops voices.

## 14. References

- [BITWIG-MOD] Bitwig Studio User Guide, "Modulators", read 2026-12-22, <https://www.bitwig.com/userguide/latest/modulator>.
- [BITWIG-UMS] Bitwig Studio User Guide, "The Unified Modulation System", read 2026-12-22, <https://www.bitwig.com/userguide/latest/the_unified_modulation_system>.
