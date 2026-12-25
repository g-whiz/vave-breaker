# Sequencer

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-25 |
| Applies to | The portable crate `vave-seq`: clock, steps, clips, scenes, note effects, and tunings |

## Abstract

The sequencer turns clips, keys, and MIDI notes into events with an exact frame. An integer clock counts musical time without drift and without 64-bit arithmetic. Clips loop and take their notes and automation from two pools of fixed size, and a chain of note effects changes the notes before they reach the instrument. A table of sounding notes guarantees that every note that starts also ends.

## 1. Introduction

The owner decided on values per step (OD-15), three values per note (OD-16), scenes (OD-17), the note effects and tunings (OD-25, OD-26, OD-29 to OD-33), recording before the note effects (OD-28), at most 4 tracks (OD-4), looping clips (OD-36), 4 clips per track to start with (OD-37), empty places in scenes (OD-38), the start of the maqam tunings (OD-39), one random seed per project (OD-40), the phantom step (OD-41), step values that replace the value of the knob (OD-42), the tuning as a note effect of each track (OD-45), the content of M6 (OD-46), the glide curves (OD-47), at most one break track (OD-49), at most 4 sounding drum hits (OD-50), at most 2 drum tracks (OD-52), 4 scenes (OD-56), swing as an edit of a clip (OD-120), and the chance, the level, and the lengths of repeats (OD-121 to OD-123). Everything else here is a proposal. Section 3 of `docs/design/architecture.md` holds the decisions, and its Section 5 the proposals cited as PROP. The layout of the screen and the controls is out of scope.

## 2. Terminology

Section 2 of `docs/design/architecture.md` defines clip, scene, tuning, and the note effects. Section 2 of `docs/design/modulation.md` defines lane, keyframe, and segment.

- pulse: 1/960 of a quarter note, the unit of musical time.
- song position: The place in the song, which moves only during playback.
- free-running position: The place that goes on while playback is stopped. It starts from the song position at each stop.
- origin: The song position at which pass 0 of a playing clip began, or would have begun.
- pass: One run through a clip, counted from 0 at its origin.
- phantom step: The setting of a lane at the end of its clip. It is never played as a step.
- live note: A note from a key or from MIDI. A sequenced note comes from a clip.
- parent: The note from which a note effect made another note.
- gate: The part of an interval for which an arpeggiated note sounds.

## 3. Time

### 3.1. Clock

With 960 pulses per quarter note, sixteenths (240), their triplets (160), and MIDI clocks (40) are whole numbers. The sample rate is 24 MHz / 544, or 750,000 / 17 frames per second (Section 5 of `docs/research/hardware.md`). At a tempo of T units of 0.01 BPM, a frame therefore lasts exactly 17 T / D pulses, with D = 4,687,500.

- The clock adds the increment N = 17 T to a `u32` per frame and counts a pulse whenever the sum reaches D. It keeps the remainder R, so no error accumulates, even when the tempo changes. Tempo changes and all other commands take effect at frame 0 of the next block.
- T runs from 2,000 to 30,000 (20 to 300 BPM). A block adds at most 128 x 510,000 = 65,280,000, so 32 bits suffice. The crate uses no 64-bit multiply or divide, because such multiplies can fail on the chip (Section 9 of `docs/research/hardware.md`).
- Both positions are a `u32` of quarter notes plus a pulse, and wrap after 27 years at 300 BPM. End times and waiting notes use a separate `u32` count of pulses that no command changes, so a jump does not move them. They are compared by their wrapping difference.
- An event gets the first frame at or after its pulse. With R at frame 0, the k-th pulse after the current one is reached at frame ceil((k D - R) / N) for k from 1. R is less than D, so the difference is never negative, and k is at most 14.
- The block contains the pulses up to k = floor((R + 127 N) / D). A pulse first reached at frame 128 belongs to the next block, where it is the current pulse and gets frame 0. The reader remembers the next pulse to play, so each pulse is played once.
- The type `SongPosition` of `vave-mod` holds a fraction of a quarter note in units of 2^-32. For pulse p and remainder R, it is 4,473,924 p + floor(4 p / 15) + floor(398 R / 417). Every step fits into 32 bits, and the error is at most 6 units and does not accumulate.

### 3.2. Swing

Swing is an edit of a clip and no part of playback. The owner decided this on 2026-12-25 (OD-120): "swinging a clip is an operation that modifies the note positions on the clip and it's not a per note value". The user selects the grid that swings, and all notes of the clip move. Neither a note, a clip, nor the project stores a swing, and `next_block` knows only the step and the micro-timing of a note.

The form of the interface is open. The owner wants to settle it later. The rest of this section is a proposal.

`Edit::Swing { clip, grid, amount }` takes a grid of quarters, eighths, sixteenths, or thirty-seconds, and an amount of 50 to 75%. With a grid interval of G pulses, the clip forms pairs of 2G pulses that count from its start. The amount s is the share of a pair that its first interval takes afterwards. A time x in a pair comes later by min(x, 2G - x) (s - 50) / 50 pulses, rounded to the nearest. The first interval is thus stretched and the second one squeezed.

- All times keep their order and stay in their pair. A note that lies between the grid points moves in proportion, so what was played by hand keeps its feel. Moving only the notes on the grid points could change the order of the notes.
- The grid interval has to consist of whole steps, or the edit is refused. A clip of sixteenths can therefore swing quarters, eighths, and sixteenths, and a clip of triplets can only swing a grid of which its step is a whole part, such as quarters.
- A note takes the step that is the nearest to its new time, and the rest becomes its micro-timing. In the middle between two steps, it keeps its own step or takes the earlier one. The micro-timing ends just below half a step, so a note that would lie exactly there plays up to 1/256 of a step and 1 pulse earlier. For steps of up to 256 pulses, every other new time is exact, and for longer ones it is within 2 pulses.
- The end of a note moves by the same rule as its start, so two notes that touch still touch, to within this rounding. A note lasts at least 1 pulse, and one that is longer than its clip keeps its length.
- The repeats of a note divide its new length evenly (Section 4.1). A roll starts later and does not swing in itself.
- A pair that the end of the clip cuts stays as it is, because its second interval would have no end.
- A note that moves into the last half step of the clip goes to the first step with an early micro-timing. It then belongs to the next pass (Section 4.1), so it does not sound at the end of a pass after which the clip stops. An early note on the first step moves with the last pair.
- The notes after the last step, which do not play, move as well, in the pairs that begin there. They never come into the part that plays. The last of the 64 steps has no step after it, so a note there stays on it.

The edit does everything or nothing. It is refused if two notes with the same pitch would get the same step, or if a step would get more than 8 notes, because a step can hold neither. No note is ever lost or merged. The equal notes of a hi-hat on every sixteenth can therefore swing eighths only up to 62%, because above that the third and the fourth of them belong to the same step. If the grid interval is the step of the clip, a note that lies on its step never leaves it, so straight notes are never refused. Question 7 in Section 12 asks the owner whether this limit is acceptable.

A second swing starts from the present times, because the clip does not know that it has swung. Two swings of 60% in a row therefore move the second sixteenth by 48 pulses and then by 38 more. A swing of 50% changes nothing. The way back is the undo, for which the edit is one change (Section 6.3).

While the clip plays, a note that keeps its step still plays exactly once in this pass (Section 4.1). One that gets another step counts as a new note there. It plays in this pass if its new time has not passed, also if it has already played at its old time.

The steps, the position in the clip, the keyframes, and the lanes stay straight, because the edit moves only notes. A held value on the step of a late note therefore changes before the note, and question 6 in Section 12 asks about that. An arpeggiator will have no swing from the clip. Whether it needs one of its own is open.

Times relative to an origin are signed, because a segment can begin before position 0.

### 3.3. Transport

- Start sets the song position to 0 and gives every clip the origin 0.
- Stop ends the sequenced notes, drops the waiting ones, clears the segments, and leaves held keys alone. A second stop calls `release_all` (Section 7.2) for every track.
- Continue goes on from the song position, sends the segments of that position again, and does not play notes whose start has passed. That includes early notes, because they already played before the stop.
- A jump goes to a sixteenth from 0 to 16,383. It ends notes as a stop does and gives every clip the origin 0, so each clip takes the step and the pass that it would have after playing from the start.
- Synchronized modulators get the song position during playback and the free-running position otherwise. A stop needs no jump, because the free-running position starts from the song position. The crate announces start, continue, and jumps to `vave-mod` with `set_position`.
- Start, continue, and a jump each send a clip start with the origin for every playing clip. A launch on the same track in the same block replaces it, so one clip start per track is enough. A modulator that restarts with the clip therefore has the same phase after a jump as after playing from the start. A new pass is not a clip start.
- If a jump and a launch fall into the same block, the clip start of the jump is lost. A modulator that restarts with the old clip can then have the wrong phase until the launch. This design accepts that, because it lasts less than a block.

### 3.4. External MIDI Clock

MIDI sends 24 clocks per quarter note and counts the song position in units of 6 clocks, with 14 bits [MIDI]. External start, stop, continue, and song position messages act like the commands of Section 3.3. The first clock after a start message is the first beat [MIDI-SYNC], so playback begins at frame 0 of the next block, and the phase correction removes the delay.

The firmware passes each message with its arrival frame. The crate fits a line through the last 25 clocks by least squares, or through those that it has. The slope gives N, and the end of the line gives the phase. The fit uses `f32`, and the clock itself stays in integers.

A phase error is removed within a quarter note, and the position never runs backwards. An estimate outside 20 to 300 BPM is limited to that range. The crate then stops correcting the phase, plays on at the limit, and reports the state in `status`. After 500 ms without a clock, playback stops.

### 3.5. Output of a Block

For each block, CPU0 fills this output for the job of Section 6.1 of `docs/design/architecture.md`. CPU1 handles a control tick in the order of the table.

| Order | Item | Most per block | Bytes |
| --- | --- | --- | --- |
| 1 | New project seed, in the first tick only. CPU1 applies it to each track as `PatchChange::Seed`, with the number of the track. | 1 | 4 |
| 2 | Jump to a position, in the first tick only | 1 | 12 |
| 3 | Lane assignments of a clip, as `PatchChange::Lane`: 8 removals, then the new lanes | 2 sets per track | 34 each |
| 4 | Clip start: frame and origin | 1 per track | 12 |
| 5 | Segments, or none to clear a lane: tick, lane, and segment | 16 per track | 20 each |
| 6 | Note ends: frame and identifier | 32 per track | 4 each |
| 6 | Note starts: frame, identifier, number of the note after key and mode (Section 7.3), pitch after tuning, the three note values, the note count, and the start of a glide (Section 7.4) | 16 per track | 24 each |
| 7 | Position at the end of the tick | 4 | 8 each |

With counts, a flag, and padding, a track takes 68 + 12 + 320 + 128 + 384 + 8 = 920 bytes, and the output of 4 tracks 4 x 920 + 4 + 12 + 32 = 3,728.

- The notes of a step that lie on the same pulse start in the order of their stored pitch byte, so fixed notes come before degrees and lower ones first. The order in which the user added them has no effect. It could otherwise change which voice a note gets and which notes are stolen, also through a save, which sorts the notes (Section 5.4 of `docs/design/project-format.md`). If a chord has more notes than its track has voices, the order also decides which ones are lost. On a synthesizer or sampler track these are the higher notes, because no note takes the voice of one that starts in the same tick, so a track with one voice plays the lowest note. On a drum kit they are the hits with the lower numbers, because a hit may replace one of the same tick. OD-117 replaces this rule for a sound with one voice, and question 5 in Section 12 asks the owner about the other cases.
- Ends and starts have separate lists in the order of their frames. CPU1 merges the two lists of a tick by frame, with ends first in the same frame, so a note shorter than a tick starts before it ends.
- The number of a note start selects the drum hit or the chop of a sampler. The pitch cannot select it, because a fine offset of 100 cents gives hit 5 the pitch of hit 6. Neither the tuning nor the fine offset changes the number.
- The note count, which `vave-mod` hashes for its random values, is made from the clip, the pass, the step, the pitch, and the repeat number of a sequenced note. Equal clips in two places of a track therefore get different values. Live notes use a counter of their own, so playing along never changes the random values of a clip.
- A block ends at most the 16 notes that sound at its start and the 16 that start in it, so an end always fits. A track that has used its 16 starts refuses the next one, counts it, and steals no note for it. No track can take the room of another.
- A segment goes out in the tick that contains its keyframe. Its phase belongs to the end of the tick, as in Section 7 of `docs/design/modulation.md`, so the tick already gives the new value.
- Two keyframes of a lane, or a keyframe and the end of the clip, are at least 367 frames apart unless they coincide. A lane needs at most two segments in a block: one at frame 0 for a command, and one for a keyframe or a clip start. If a keyframe and a clip start share a block, the clip start wins.
- The crate keeps the segment of each lane and searches for the next one only when it has ended. After an edit of the clip, it searches all lanes at the start of the next block and sends the segments that differ, so the user hears a changed value at once. It sends the lane assignments again whenever the `Patch` of the track has others.
- `TrackModulation::load` forgets the segments. After `resend_lanes`, the next block sends the segment of every lane again in its first tick, and the lane assignments if the loaded patch has others. From that block on, the lanes move as if nothing had been loaded. If a clip starts or the track stops later in that block, the old lanes go out for the ticks before it, so a block can hold two sets of assignments.
- When the tempo changes, the crate sends each active segment again with the same two keyframes, its phase at the end of the tick, and the new increment. The value does not jump, and `vave-mod` keeps a fixed increment per segment. An external clock can cause this in every block.
- Identifiers have 16 bits and count per track. After wrapping, the crate skips those that still sound.

A scene that changes the clips of all 4 tracks makes CPU1 prepare the lanes of all tracks in one tick. The targets and connections stay prepared, because they do not depend on the clip. Section 5.4 of `docs/design/benchmark.md` estimates the cost: with the 13 voices of the full load, the modulation takes 30% of that block at 320 MHz, or 20% without the change. The start of the notes adds 3%. These are 2 drum tracks with 4 voices each (OD-50, OD-52), the one break track with 1 (OD-49), and a synthesizer with 4. With 4 voices on each track, the modulation takes 32% of that block.

The change stays in one tick, and the benchmark times this case (proposal). The deadline applies to the whole block, so spreading the work over its ticks saves nothing. Spreading it over blocks would let new notes start with the old automation.

## 4. Clips

A clip loops: after its last step, it goes on with its first one, until another clip starts on the track or the track stops (OD-36). A clip has 1 to 64 steps, each a quarter, eighth, sixteenth, or thirty-second note, or a triplet of the last three. Clips of different lengths run against each other, and a bar has 4 quarter notes. A note takes 12 bytes:

| Field | Range | Bytes |
| --- | --- | --- |
| Step, length | 0 to 63, and 1 pulse to the length of the clip (at most 61,440) | 1 + 2 |
| Pitch, fine offset | Note 0 to 127 or scale degree -64 to 63, and -100 to 100 cents (PROP-13). On a drum track, the note is the number of the hit, and on a sampler track that of the chop, so a step can play any chop. Degree 0 is the key itself in the octave from note 60 upwards, so note 60 + key. | 1 + 1 |
| Micro-timing | -128 to 127, in 1/256 of a step | 1 |
| Level, pan, engine value | 0 to 128, and -64 to 64 for the other two. A factor of 256 converts them for `vave-mod`. | 3 |
| Chance, condition, repeats | 1 to 100%, a condition, and 1 to 8 repeats with a level that stays, falls, or rises. The level of the repeats takes 2 bits of the byte with the step. | 3 |

- Section 4.1 describes when a note with micro-timing or repeats plays.
- A note can sound into the next pass. If the same pitch starts again on a track, the older note ends first.
- The conditions are always, first pass, not first pass, pass k of every n (n from 2 to 8), fill, and not fill, where fill is a switch that the user holds. Bitwig Studio has them as Occurrence and Recurrence [BITWIG-OPERATORS]. This design leaves out its conditions on the previous note, because an edit of one note would then change others.
- A segment joins two times of the present pass.

One seed per project drives all random values (OD-40). It is frozen by default, so each start of playback gives the same values, and the user can change it. The rest is a proposal:

- Chance hashes the seed, the track, the clip, the pass, the step, the pitch, and a constant for the purpose, with the function `hash` of `docs/design/modulation.md`. Clips and tracks therefore differ.
- The modulators hash the same project seed with the number of the track, as Section 5 of `docs/design/modulation.md` states. The crate sends the seed at a start, after `reset`, and after a change of the seed.
- If the seed is not frozen, each start from the beginning of the song draws a new one from the old seed and the pulse count that no command changes (Section 3.1). Continue and jumps draw none. The project keeps the drawn seed, so freezing it repeats what was just heard. Bitwig Studio picks a new seed at each start by default and offers a fixed one [BITWIG-SEED].

Each lane has one phantom step at the end of its clip (OD-41). This proposal gives it three settings and uses the interpolation of the lane:

| Setting | From the last automated step to the end of the clip | From there to the first automated step |
| --- | --- | --- |
| Wrap (default) | Glides towards the first automated step of the next pass | The same glide goes on across the start of the clip |
| Hold | Keeps the value of the last automated step | The value of the first automated step applies from the start of the pass |
| Own value | Glides to the value of the phantom step and reaches it at the end, to within one control tick | As for hold |

- All passes sound the same. In the first pass, the steps before the first automated one therefore also follow the last column. After a jump or a launch with legato, the lane has the value that it would have if the clip had played from its origin.
- With one automated step, wrap and hold are constant. An own value glides away from that step and returns to its value at the start of the next pass. With the interpolation `Hold`, wrap keeps the last value up to the first automated step, and an own value is never heard, because it would apply only at the end.

A new module has other parameters than the old one. `Song::change_patch` therefore applies the change to the `Patch` and removes the lanes of the old parameters from every clip of the track, or it refuses the change and does neither.

A project has 4 clips per track, 16 in all (OD-37). A clip has at most 128 notes, at most 8 of them on one step, and at most 8 lanes, as `docs/design/modulation.md` assumes, each with a value or none per step.

The clips share a pool of 64 note chunks (8 notes) and a pool of 64 lane pages (16 steps), because fixed arrays of the largest size would take 40 KiB. These numbers may grow, so one module holds every count as a constant. The project format stores one version for the whole project, and only the items that are in use.

| Memory | Arithmetic | Bytes |
| --- | --- | --- |
| 512 notes, and 16 lanes of 64 steps | 64 x 8 x 12 + 64 x 16 x 2 | 8,192 |
| 16 clip headers, each with 8 lane headers of 12 bytes, of which the phantom step takes 3 | 16 x (8 x 12 + 16 + 4) | 1,856 |
| 4 scenes (a clip per track, key, and mode), 4 user tunings, maps of free chunks and pages, the seed and whether it is frozen | 4 x (4 + 2) + 4 x 28 + 2 x 8 + 8 | 160 |
| `Patch` of each track | 4 x 944 | 3,776 |
| Content of a project, in RAM | | 13,984 |
| Held, sounding, and waiting notes, effect state, pitches for glide, returned modulation | 4 x (16 x 12 + 16 x 12 + 48 x 24 + 128 + 2 x 4 x 4 + 36 x 4) | 7,360 |
| The notes of the step that each track reads, and the repeats of sounding notes (Section 4.1) | 4 x (172 + 16 x 24 + 4) | 2,240 |
| The note effects at two steps, which the notes of a block share | 4 x 2 x 24 | 192 |
| The movement that each lane makes, a count of the edits of each clip, and one of the replaced and removed modules of each track | 4 x 8 x 24 + 16 x 2 + 4 x 4 | 816 |
| Arriving notes, external clock | 32 x 12 + 128 | 512 |
| Output of a block | Section 3.5 | 3,728 |
| History for the undo (Section 6.3) | 256 x 16 + 60 | 4,156 |
| Total in RAM, 32.2 KiB | | 32,988 |

The sizes are calculated for the 32-bit device, and the crate checks those of its main types at compile time. Of the 48 KiB for the open project (Section 7.1 of `docs/design/architecture.md`), 15.8 KiB stay free. Names, the chops of a sampler, the buffer for loading and saving, and the state of the screen also need room there, and this document assigns none. The second output, in the mailbox, counts as an audio buffer.

These are sizes in RAM and not in flash, where a project is stored in another form. `docs/design/project-format.md` specifies that form, its size, and how a save survives a power cut.

### 4.1. Micro-Timing and Repeats

Section 4 fixes the range of both values. What they mean in time is a proposal, and question 5 in Section 12 lists what the owner should hear first.

A note starts m x L / 256 pulses after its step, rounded down, for a micro-timing of m and a step of L pulses.

- This lies from half a step earlier to just below half a step later. The notes of two steps therefore never change places, and only one step at a time has notes that wait. The player reads the notes of a step half a step before it.
- The whole note moves. A note that its micro-timing makes late also ends later.
- An early note on the first step sounds at the end of the pass before. It belongs to the pass of its step, for its condition, its chance, and its random values. An early note with the condition "first pass" thus never sounds at the end of a pass.
- After a start, a jump, or a launch, also with legato, a note plays at the landing if its time lies before the landing and its step begins at or after it. It keeps its length and the distances of its repeats. After a continue, no such note plays (Section 3.3).
- While a launch waits, an early note of the old clip does not play if its step lies at or after the launch (Section 5). If the launch is taken back or moves to a later time, the note plays at once. That is never after its step, because the launch would have come first.
- The note effects take the values of the lanes at the step of the note, also for an early one. The lanes of the instrument move at the time of the step. An early note therefore starts with the value of the step before, and the value of its own step arrives while it sounds.
- If a scene changes the key or the mode, an early note takes the new ones when its step begins at or after the change, so a note on the bar fits the new bar. A late note whose step lies before the change also takes the new ones if it plays after the change, like every note that starts from then on.
- An edit applies from the next block on. If it moves a note, with the micro-timing, the note still plays exactly once in this pass: it does not play again if it has played, and it plays at once if its new time has passed. A turned knob therefore neither repeats nor loses a note. A new note plays only if its time has not passed.
- After a change of the step length, a note plays only if its time in the new grid lies neither before the next pulse nor before a time that has passed in the old one. An early note on the first step of a new clip counts as not passed until it plays. The steps go on with the first one of the new grid that lies neither before the next pulse nor before a step that has played.
- If a change makes notes of several steps late, one step plays per pulse, in their order.

A note with n repeats divides its length into n equal parts, and each part is one repeat, of which the note itself is the first. The length is at most that of the clip.

- The repeats start at the time of the note plus i x length / n, rounded down, for i from 0 to n - 1. They have equal distances, also in a clip that has swung (Section 3.2).
- Each repeat sounds until the next one starts, and the last one until the end of the note. There is no gap, for any instrument (OD-123): "no gap. gaps either come from an arpegiator's gate param, or from adsr settings". Section 5.4 of `docs/design/engine.md` says how the envelope of the synthesizer starts again with each repeat.
- With a level that falls, repeat i has 4^(-i / (n - 1)) of the level of the note, and one that rises counts from the other end. The loudest repeat thus has the full level, and the quietest one a quarter of it, whatever n is. The instruments square the level (Section 4.5 of `docs/design/engine.md`), so the quietest repeat has 1/16 of the gain and is 24 dB quieter (calculated). The owner heard 1/8 of the gain and asked for less (OD-122): "not bad. definitely could go a bit quieter". They did not name the quietest level again when they heard it.
- The steps between are equal in decibels. The owner heard them beside steps that are equal in the level and chose them on 2026-12-25 (OD-122): "The first two rolls sound better." Each repeat then differs as much from the one before it as all others. Steps that are equal in the level would be small at the loud end and large at the quiet one. The share of the level is rounded to 1/256, and its product with the level of the note to the nearest of the 128 steps, and only a note with the level 0 has repeats with the level 0.
- If two repeats fall on the same pulse, the later one is left out, and so is a repeat at the end of the note. A note of 3 pulses therefore plays at most 3 times.
- The chance and the condition, also with the fill switch, are decided once, when the note starts, for all of its repeats (OD-121): "chance should skip the note (and thus the whole roll)".
- All repeats keep the number, the pitch, the pan, and the engine value of the first one. A new key, mode, or tuning applies from the next note on. The random values differ between the repeats, because the note count contains the number of the repeat (Section 3.5).
- Only the first repeat glides (Section 7.4). The next note glides from the last repeat that sounded.
- A repeat counts as a new note for the 16 starts of a block and for the voices of the engine. In the table of sounding notes, it takes the place of the repeat before it, so a repeat never steals a note, and the track counts it as the latest one. If the block has no start left, the crate counts a refused start, and the repeat before it sounds on until the next one. In a frame, repeats start before new notes, so a roll can take the last of the 16 starts from a new note, which then does not play.
- Everything that ends the note ends its repeats as well: the same number again, also from a key, a launch, a stop, `release_all`, and stealing. An edit of the clip, also a swing, does not alter repeats that have begun, just as it does not move the end of a note that sounds.

## 5. Scenes and Launching

A project has 4 scenes (OD-56). For each track, a scene starts a clip, stops the track, or leaves it alone, and it can set the key and mode (OD-32). An empty place leaves the track playing (OD-38), while Bitwig Studio stops it [BITWIG-LAUNCH]. A launch waits for the next multiple of the launch quantization in the song: off, a sixteenth, a quarter, or 1, 2, or 4 bars. The default is 1 bar, as in Bitwig Studio [BITWIG-PANEL].

A later launch on a track replaces a waiting one. A jump computes the time of a waiting launch again, and a launch while playback is stopped takes effect when playback next starts or continues.

A command takes back the launch that waits on a track, and another one takes back everything that waits from scenes, with the key and mode (proposal). Neither brings back an earlier launch that the later one had replaced.

- `CancelLaunch` names a track and leaves the rest of a scene waiting, with its key and mode.
- `CancelScene` names no scene, because two scenes that were started one after the other can both wait, each on some of the tracks. Taking back only one of them would leave a part of the other. A launch that the user made on one track stays.
- Once a launch has taken effect, there is nothing to take back, so a late command changes nothing.
- After a start, and before the next block, the launches still wait. A launch that is taken back then leaves the track with the clip that it played before, which starts again with the song.
- An early note of the old clip can wait because of a launch that is then taken back. Section 4.1 says when it plays.

The origin of the new clip is the time of the launch. With legato, the clip takes over the origin of the clip that played, or the start of the song if none did, so it begins at the time since that origin, modulo its own length.

While a launch waits for time t, no note of the old clip plays whose step lies at or after t. The time of the step counts before micro-timing and humanize, so such a note does not play early either. The change follows the order of the table in Section 3.5:

1. The new lanes, the clip start, and the new segments apply, as Section 7 of `docs/design/modulation.md` states. They apply to the whole tick, so the old notes can hear the new lanes for less than a tick before they end.
2. All sequenced notes of the track end, with the notes that effects made from them, and waiting ones are dropped. Held keys and notes latched from keys go on, and an arpeggio over them keeps its place.
3. The new notes start. The new key and mode apply to notes that start from now on (PROP-16), and to the early notes of Section 4.1.

## 6. Recording and Controls

- Live recording stores a note before the note effects (OD-28). It takes the nearest step and keeps the rest as micro-timing, or drops the rest if record quantization is on. The key release sets the length, up to that of the clip. The clip first plays the note in the next pass, because the key already sounds.
- Live recording adds to the clip or replaces the steps that it passes, and a turned encoder writes its value into a lane at each step. If a pool is full, the note sounds and is not stored, and `status` reports it.
- In step recording, a pressed key enters its note at the step of the cursor, which is the selected step. A knob moves the cursor, and releasing the keys does not. A key that is held while the cursor advances lengthens its note through these steps (OD-76). Section 5.8 of `docs/design/interface.md` proposes how notes are shortened, removed, and split.

The firmware decides what the 27 keys, 14 buttons, and 7 encoders do. The crate gives it:

- Note start and end by key. The end names the key and neither the note nor the track, and the crate remembers both (rule 3 of Section 7.2). A change of octave or track during a held key therefore leaves nothing sounding.
- Layouts from key to pitch (chromatic, degrees of the mode, drum hits, chops), and edits of a step, of the values of a held note (OD-78), launches, fill, transport, and tempo. For clips of drums and breaks, a page of 16 steps leaves 11 keys for other uses. For a melody, all 27 keys play notes (OD-76).
- The current step, the content of a page, playing and waiting clips, and the use of each pool, for the LEDs and the screen.

### 6.1. Status

`Sequencer::status` returns a small value that borrows nothing, so the firmware can take it after a block, keep it, and draw a whole frame from it. By PROP-4, the screen and the sequencer run on the same core. If they ever do not, the value can go through the mailbox like any other data.

- The status belongs to one moment, the start of the next block, and holds what the last block used. If the user edits a clip after that block, the status follows with the next one, so its step can lie after the new end of the clip until then.
- For each track, it names the clip that plays, or that the next start would play if no launch waits, and what a waiting launch will do. While the song plays, it also gives the position in the clip and the pulses until the launch.
- A stopped song has no position, because the next start begins at step 0, and no time until the launch, because the launch waits for that start. After the start, both appear with the first block.
- The position is the step and the part of the clip that has passed, from 0 to just below 1. It leaves out the micro-timing of the notes, so it moves evenly.
- A change of the step length or of the number of steps during playback moves the position to the new grid at once. Until the next step plays, the position can go back or show a step that did not play.
- The use of each pool comes from `Song`, which the screen reads anyway.
- The tempo and the launch quantization are those of the last commands, also before a block has used them.
- For each track, the status gives the key and mode in force, which come from a lane, the patch, a scene, or the project (PROP-15). It also gives the note that a pitch would play now, so that the screen finds the piano key of a stored degree, or none if the track drops the note. The tuning does not change that note. `status` takes the patches for this reason.
- `Command::Scene` carries the index of the scene, and each track remembers which scene its launch came from. A scene plays while at least one track still does what it launched there, so two scenes can play at once. A launch on one track takes only that track out of its scene. A scene that launches nothing never plays.
- A scene waits while one of its launches or its key and mode wait. The scenes stay over a stop, because the next start goes on with their clips, and `reset` forgets them.

### 6.2. Splitting a Note

`Edit::Split` names a clip, a step, and a pitch. It ends the note with that pitch that sounds on the step there, and a second one begins (proposal). `ClipView::note_at` finds the same note for the screen: the one with the latest start at or before the step, also across the end of the clip, if it still lasts there. An older and longer note does not count, because the player ends it when the same pitch starts again.

If the later note has a chance or a condition and does not play in a pass, the older one sounds on in that pass. The search ignores this, because it would otherwise depend on the pass. A split then finds the later note, or none if that one is already over.

It is one edit, because the two edits `Edit::Note` for the second part and `Edit::Note` for the first cannot replace it safely. `Edit::Note` overwrites a note with the same step and pitch, so it would destroy one that already begins there. A block or a full queue between the two edits would also leave the clip with both the long note and the new one.

- The edit does everything or nothing. It is refused if no such note sounds on the step, if the note begins on that step, and if the step, the clip, or the pool has no room for another note.
- Both parts keep every value: the fine offset, the micro-timing, the level, the pan, the engine value, the chance, the condition, and the repeats.
- The lengths of the parts add up to the time for which the note sounded, which is at most the length of the clip. If the clip became shorter after the note was stored, the rest of the stored length is lost.
- The length of a note counts from the time at which it plays, with its micro-timing. The same micro-timing on both parts therefore leaves neither a gap nor an overlap.
- Each part plays all repeats within its own length. A note with 4 repeats becomes two notes with 4 repeats each.
- Each part draws its own chance. With a chance of 50%, both parts play in a quarter of the passes.
- Each part follows the condition in the pass in which it begins. If a note lasts across the end of the clip, its second part lies at the start of the clip and so belongs to the next pass. That part also plays at the start of the first pass, where the whole note did not sound.
- A note that already sounds goes on as it started. If the second part plays in the same pass, the older note ends in the frame in which the second one starts, because they have the same pitch. The parts of a scale degree have the same pitch only if the key and the mode have not changed since the older note started. If the second part does not play, or if its step has passed, the older note keeps its old end until the next pass.

### 6.3. Undo

A change to a clip applies at once and without a question, so the user needs a way back. `vave-seq` keeps the history, and the interface decides what one step is and which controls undo and redo. Section 12 asks the owner two questions about this.

One step is what the user did in one gesture, and not one `Edit`. These rules for the interface are a proposal:

- A step begins with the first change after all keys were released. It ends when all keys are released again. A held note whose knob passes 40 values is therefore one step, and so are a chord that is entered together and a note whose key is still held while its values change.
- If no key is held, turning one knob is one step, until the user turns another one, presses a key, or pauses for 1 s.
- What the firmware changes as a consequence belongs to the step, such as a clip that becomes longer because of a new note.
- A step that leaves everything as it was, such as a knob turned up and back, is no step.
- Launches, scenes that are started, transport, mutes, and fills are playing and not editing. The undo leaves them alone.

Three ways to go back were compared. The RAM is calculated. The cycles come from the emulator with the calibrated costs of `just device-cost` on 2026-12-24, and those marked as estimates are calculated from them. A block has 928,000 cycles.

| | Old values in a ring | Copy of the affected clip | Copy of the song |
| --- | --- | --- | --- |
| RAM for one step | 16 bytes for each changed note or value | 372 bytes for a clip with 16 notes and 2 lanes of 8 values, 2,676 for the largest | 10,256 bytes, and 14,032 with the patches |
| Steps in 4 KiB | 256 with one change each | 11 of the smaller clips, 1 of the largest | None |
| Time to record | 23,000 cycles for a note in a full clip while the step is short | About 7,000 cycles at the start of a step (estimate) | 25,700 cycles at the start of a step |
| Time to go back | 4,800 cycles for one note, and 227,000 for the fullest clip | About 7,000 cycles (estimate) | 25,700 cycles |
| Changes in several clips | One step | A copy of each clip | One step |
| Scenes, tunings, and the seed | The same ring | Need a second way | Included |

The crate uses the ring of old values. It gives by far the most steps, and most steps change one or two things. The copy of the song is the simplest, but two steps would take 20 KiB, and only 19.8 KiB would be free without the undo.

`History` takes 4,156 bytes and holds 256 entries. The firmware keeps it beside the `Project`, whose methods `edit_song_in`, `undo`, and `redo` take it, and calls `end_step` when a gesture ends. The rules for keys and the pause of 1 s therefore belong to the interface, and the crate knows nothing of them.

- An entry of 16 bytes names a place and holds what was there before. A place is one of the 128 places of a clip for notes, up to 6 neighbouring values of a lane, the settings of a lane or a clip, or an item of a scene, half a tuning, or the seed.
- A place for a note has a number, and the entry does not search for the note by its step and pitch. An undo therefore needs no search.
- Within a step, only the first change of a place makes an entry. The 40 values of a knob take one entry.
- Undo exchanges each entry with the present content of its place. Afterwards, the entries hold what redo needs, so redo takes no more RAM. A new change after an undo drops the steps that redo could still bring back. A refused edit, or one that changes nothing, does not.
- Undo first empties places, then gives chunks and pages back, and only then fills others. The song had room for the result before, so no limit and no full pool can refuse it.
- A cleared clip takes at most 128 + 8 x 4 x 3 + 8 + 1 = 233 entries, so it always fits into one step.
- If the ring is full, the oldest steps are lost, each as a whole. The present step never loses a part.
- `end_step` forgets a step that has left everything as it was, and so does an undo before the end of the step. The changes of that step have still ended the redo and taken room from the oldest steps.

A step with more than 256 entries does not fit. The change that would exceed them returns the error `StepTooLarge` and leaves the song as it was, so no undo ever restores half a gesture. An edit that the song refuses, that changes nothing, or whose places the step already holds passes at the limit too. This is what the interface then does (proposal):

- It asks whether to go on without an undo. The edits of the gesture up to there stay in the step.
- If the user declines, it ends the gesture. One undo takes back what was done, such as the first two of four cleared clips.
- If the user agrees, it makes the remaining edits with `Project::edit_song`, which goes past the history and so empties it.

A larger ring was compared. The largest gesture that is realistic clears a track with four full clips. Together they can hold all 512 notes and all 64 pages of the pools:

| | Entries of 16 bytes | Whole clips in a denser form |
| --- | --- | --- |
| Arithmetic | 512 notes + 64 x 3 parts of pages + 32 lanes + 4 settings = 740 entries | 512 x 12 + 64 x 32 + 4 x 116 |
| RAM for this one step | 11,840 bytes | 8,656 bytes |
| More than now | 7.6 KiB | 4.5 KiB, if both forms share one buffer |
| Effect on the rest | A position no longer fits into a byte | A second kind of entry of variable length, for which undo and redo have to swap a clip with its stored form |

The ring keeps 256 entries. They cover four clips of 63 notes with settings of their own and no lanes, or four of 40 notes with two lanes of 16 steps each. A denser form would take about 28% of the 15.8 KiB that are free, for a gesture that is rare and is now refused instead of half undone.

These are the slowest calls, measured as in Section 12. The stack is that of the deepest path from the call, and `next_block` needs 1,360 bytes on its own. The path of `apply` is that of a swing, whichever edit it gets:

| Call | Instructions | Cycles | Share of a block | Stack in bytes |
| --- | --- | --- | --- | --- |
| `apply`, for one note while the step holds 255 entries | 26,100 | 64,100 | 7% | 2,230 |
| `apply`, to clear the fullest clip as the first change of a step | 48,200 | 149,000 | 16% | 2,230 |
| The same while the step holds 23 entries | 77,900 | 244,000 | 26% | 2,230 |
| `apply`, to split a note in a clip that has 126 notes afterwards, while the step holds 254 entries | 81,000 | 223,000 | 24% | 2,230 |
| The same with 256 entries, which is refused and put back | 83,000 | 228,000 | 25% | 2,230 |
| `apply`, to swing 128 notes on 64 steps, of which most get another step | 126,800 | 349,000 | 38% | 2,230 |
| `undo` of a step with 256 notes in full clips | 32,200 | 83,100 | 9% | 800 |
| `undo` of a step that has not ended, with 256 entries of which all but one are back at their old values | 76,600 | 189,000 | 20% | 800 |
| `undo` of the cleared clip and 23 other notes | 86,500 | 234,000 | 25% | 800 |
| `redo` of the same step | 92,100 | 248,000 | 27% | 780 |
| `undo` of a step that removed 48 notes and all lanes of two clips, with every page of the pool | 99,300 | 264,000 | 28% | 800 |
| `redo` of the same step | 106,500 | 273,000 | 29% | 780 |
| `end_step` with 256 entries that are all back at their old values | 110,300 | 325,000 | 35% | 230 |

`end_step` stops at the first entry that has changed, so it takes this long only if the whole step has cancelled itself out.

An undo or a redo is one call, and the song changes as a whole between two blocks. It is not spread over several blocks, because the player would then play half a step.

`next_block` takes 50,000 cycles in the median block while 4 clips play and 655,000 in the slowest one known (Section 12), where the tempo and a lane of every track change and 32 live notes arrive. The slowest calls do not fit beside that block. The interface therefore holds expensive calls back. These rules are a proposal, and the numbers in them are choices that M5 has to check:

- Expensive calls are an undo, a redo, `end_step`, and the edits that clear a clip, remove a lane, split a note, or swing a clip. All others are cheap.
- All calls for the song wait in one queue and run in the order of the gestures. Later edits, undos, and redos wait behind an expensive call, and none overtakes it.
- Before each `next_block`, the interface runs calls from the queue until it has run one expensive or four cheap ones. At most, that is three cheap calls and one expensive one, or 58% of a block. M5 also has to measure how much a quiet block leaves free.
- An expensive call waits for a quiet block. That is one for which the firmware passes no launch, start, stop, or change of the tempo, and at most 8 live notes. The interface knows this before the block, because it passes all of these itself.
- The wait ends 8 blocks, or 23 ms, after the call entered the queue. From then on, it runs as soon as it is the first one. In the worst block, both together then need more than a whole block, which only the lead of CPU0 over the output can cover. M5 has to show how long that lead is.

A gesture of several edits is not one change for the player, with or without the queue. If a gesture clears four clips, they become empty in four different blocks, 9 ms from the first to the last without other work. A track plays only one clip, so clearing the clips of a track is heard as one change. If the clips of several tracks are cleared, the tracks fall silent up to 9 ms apart, or up to 32 ms apart if some of the calls wait for a quiet block. An undo of the gesture brings all of them back in one block.

While the clip plays, an undo is an edit like any other. The whole step changes between two blocks, so the sequencer never plays half of it. A sounding note keeps its end. A note that comes back plays when its step is next reached, and a lane has its old value in the next block. After an undo of the length of a clip, the position follows from the origin of the clip, as after any change of the length. Undo returns what the first change of the step belonged to, such as the clip or the scene, so the screen can show it, because the user may have moved on to another one.

Some changes cannot be undone. A new module, or a modulator of another kind, removes lanes from up to 4 clips, and an undone lane could then move a parameter of the wrong module. Two answers were compared:

| | Empty the history | Mark a border |
| --- | --- | --- |
| Undo | Ends at the change | Ends at the change |
| Older steps | Are gone, and their room is free | Stay in the ring, where nothing can reach them |
| Further code | None | An entry for the border, and a check in undo and redo |

The crate empties the history, because the user sees no difference. A border becomes useful only if the change can itself be undone later, and then it is an ordinary step.

A new module does this only if a lane depends on it, which means that a clip loses a lane, or that an undo or a redo could bring back a lane of that track. Otherwise, all steps stay, as they do after a module for an empty place, because `Project` refuses a lane whose parameter no module has.

`Song` counts its changes, and the history compares the count. If a change went past the history, it empties itself. This covers a load, which begins with `Edit::Reset`, and any mistake of the firmware. An edit without an effect and a changed value in a patch do not count. `Song` also counts the modules that each track loses or replaces, and after one, the history looks through its entries for a lane. A program that puts another `Project` in the place of the old one calls `clear`. Saving keeps the history.

Edits outside the sequencer are the values and modules of a `Patch`, the chops, and the mixer:

- The user expects the undo to take back the last change, whatever it was. This document therefore proposes one history in the order of time, and not one for each screen.
- For this, `History::record` takes a key of 16 bits and an old value of 12 bytes that the crate cannot read. Undo and redo hand them back to the caller, which exchanges them with the present value. No firmware uses this yet.
- The proposal for the first version covers clips, scenes, tunings, and the seed. If the last change was a knob of a filter, the undo then takes back an older change of a clip. The screen has to say what was undone.
- Values of a patch come next. The channel of a track is part of its patch, so this includes the mixer. The firmware also has to send the old value to CPU1. Chops come after that. Modules need more than 12 bytes and an answer for their lanes.

## 7. Note Effects

### 7.1. Rules for All Effects

The chain has the fixed order of Section 6.5 of `docs/design/architecture.md`, which differs from the order in which OD-25 lists the effects. Its parameters follow Section 3 of `docs/design/modulation.md`, and this design uses 30 of the 36 that its Section 6 plans. Choices, such as a rate or a pattern, are automated by steps and not modulated. Numbers, such as the repeat count, can be modulated. A lane on a choice plays as `Hold`, whatever interpolation the clip stores, because the values between two choices mean nothing.

- An effect reads its parameters when it starts a note and keeps them for that note. The crate itself replaces the base value by the value of the lane (OD-42), at the time of the step for a sequenced note and at the start of any other, so a value locked on a step applies to that step.
- CPU1 returns only the sum of the modulation with a finished block, and the crate adds it. This part is at least one block (2.9 ms) old, which is the proposed answer to question 11 in Section 10 of `docs/design/architecture.md`. If a block is missing, the last sum applies, and before the first block the sum is 0.
- The effects key and mode and tuning belong to the module `MELODIC_EFFECTS`. Every melodic instrument needs it. A track without it plays in C, in all 12 semitones, and in equal temperament, whatever the scene or the project says, which suits drums and breaks.
- Each effect can be off. Switching one off ends the notes that it made. A held key whose own note sounds goes on, and any other held key stays silent until it is pressed again. Switching the arpeggiator on ends the notes of held keys and plays them from the next step of its grid. Switching latch off ends the notes whose keys are up.

### 7.2. No Hanging Notes

The invariant is that exactly one end with the same identifier follows every note start that leaves the crate. These rules keep it:

1. A table per track holds up to 16 sounding notes, and a note leaves it only when its end enters the output. If the table is full, the oldest note is stolen, which means that it ends to make room for the new one. An end for an unknown note is ignored.
2. If a note has to end in the frame in which it started, because it is stolen or its pitch starts again, its unsent start is removed from the output. Every other end lies at least one frame after its start and may fall into the next block.
3. Each entry has an end time or a holder: a held key, a held MIDI note, or the latch. A MIDI note whose end never arrives counts as held until the second stop, because nothing distinguishes it from a held key. A note end matches only the entry whose key is down, and not a latched one whose key is up. If a source that is already down starts a note again, its old note ends first, on whichever track it is.
4. When a holder goes away, its entries end at once or with their gate, and their waiting notes are dropped. After a key release, the rest of a burst or bounce still plays. A clip change, a stop, an effect that is switched off, and a new instrument end the affected notes at once.
5. `release_all` clears the held notes, the latch, the waiting notes, and the state of the effects, and marks each sounding note to end at frame 0 of the next block. It also removes the note starts of that track that arrived before it and still wait for their block, but keeps later messages. The firmware calls it when USB disconnects and at the MIDI messages for all notes off and all sound off.
6. A track holds 16 held notes and 48 waiting ones. A 17th held note replaces the oldest, which is dropped even when it is latched, and its notes end as if its key had been released. A note to which the effect gives repeats takes one waiting entry, which holds the next time and the number of repeats that remain. The repeats that a clip stores need none, because they stay with the entry of the sounding note (Section 4.1). If the waiting list is full, the crate drops the new note and counts it.

### 7.3. Behaviour

| Effect | Parameters | Behaviour |
| --- | --- | --- |
| Latch | Off, hold, or toggle | Hold keeps released notes until the first note after all keys are up. Toggle ends a note when its key is pressed again. |
| Chords | Shape or off, inversion, level of added notes | Adds up to 3 notes, counted in degrees of the mode, or of the major scale without a mode. They end with their parent. |
| Arpeggiator | Pattern (off, up, down, up-down, as played, random, all), rate, 1 to 4 octaves, gate, restart | Plays the held notes in turn on the grid, or from the first key when playback is stopped. A key at most a quarter of a step late plays at once. The step number modulo the number of held notes picks the note. After the last release, only the gate runs out. |
| Strum | Interval (0, which is off, to a sixteenth), direction (up, down, alternate), level slope | Delays the notes of a chord in order of pitch, with their ends if they are sequenced. A key released before its delayed start drops the note. |
| Repeats | Mode or off, count, rate, last level, steps, hits, rotation, ratio | Ratchet divides the note into equal parts, or one interval of the rate for a live note. Burst plays a count of notes at the rate. Euclidean spreads hits evenly over steps until the parent ends. Bounce, a later mode (OD-26), multiplies each interval by 50 to 95% until the count or 15 pulses are reached. Burst and bounce finish after their parent ends, because a short drum hit would otherwise cut them off. The repeats that a clip stores per note run as a ratchet, even when the effect is off. |
| Randomize/humanize | On or off, chance, timing, level, pitch, engine value | Drops or changes each note by the hash of Section 4. Sequenced notes use the pass and the step, and live notes a count of their own, so playing along does not change the clip. Notes made from one parent add their number. |
| Key and mode | Key, mode, rule (nearest, up, drop) | Turns degrees into notes, and moves or drops notes outside the mode. Without a mode, a degree is a semitone. |
| Tuning | Off, a built-in tuning, or one of the 4 user tunings | Adds the offset of Section 8. Off is equal temperament. |

Timing moves a note by at most 30 pulses, or 16 ms at 120 BPM. While randomize/humanize is on, the track reads 30 pulses ahead, so generated notes can play early, and a live note can only be late. The reader keeps its own position, so switching the effect neither skips nor doubles a step. Bitwig Studio also offers early notes in Humanize, and its Ricochet simulates balls in a room, a different model from bounce [BITWIG-NOTEFX].

The override of a track for key and mode (OD-29) is the base value of these two parameters in its `Patch`, where the first choice of each means "as the scene or the project". A note that lies outside 0 to 127 after this effect moves by octaves into that range.

### 7.4. Glide

The synthesizer makes the glide, with its time and curve (OD-47, Section 6.7 of `docs/design/architecture.md`). For each note start on a synthesizer track, the crate gives it the pitch from which the note glides, after tuning, or none. It also says whether the earlier note still sounded or ended in the same frame, so the synthesizer can limit glide to connected notes.

- A note glides from the note that started before it on the track, even after a rest or a clip change. The first note after a start, a jump, `release_all`, or `reset` has no such pitch. In an arpeggio, each note glides from the one before.
- Notes that reach strum in the same frame are a chord, and a single note is a chord of one. Strum gives each note only its number in the chord, counted from the lowest. A note glides from the note with the same number in the previous chord, or from the highest one remembered if there is none.
- The crate reads the pitch when the start enters the output, and it remembers only notes that really started. It keeps two sets of 4 pitches per track, the previous chord and the one being built. When the first note of a new chord starts, the set being built becomes the previous one, so strummed notes also glide from the previous chord. A late note of an older chord is not remembered.
- Of the notes that repeats make from one parent, only the first glides. The others start at their own pitch, so a glide longer than the first repeat is cut off.

## 8. Tunings

The tuning is a note effect of each track, and neither the project nor a scene sets one (OD-45). A changed tuning or key applies to the next note, and sounding notes keep their pitch (PROP-16). A tuning is a table of 12 offsets in units of 0.1 cent, one per semitone above the key that the track uses, and it repeats at the octave. The pitch is the note, plus its fine offset, plus the entry for (note - key) modulo 12. An offset may be up to 1,200 cents, an octave, in each direction (proposal), so a pitch can lie outside the range of the notes.

The built-in maqam tables start from plain quarter tones (OD-39): they lower the listed semitones of equal temperament by 50 cents. Arab theory divides the octave into 24 equal quarter tones [ARAB-TONE].

| Maqam, tonic | Semitones of the mode | Lowered | Steps in quarter tones | Cents above the tonic in sources |
| --- | --- | --- | --- | --- |
| Rast, C | 0 2 4 5 7 9 11 | 4, 11 | 4 3 3 4 4 3 3 | Third: 351.6 [ALDERBI], 354.6 (Maqam World). Turkish: 365 to 377. |
| Bayati, D | 0 2 3 5 7 8 10 | 2, 9 | 3 3 4 4 2 4 4 | Second: 151.2 [ALDERBI], 150.7 (Maqam World). Turkish Ussak: 130 to 142. |
| Sikah, E half-flat | 0 1 3 5 7 8 10 | 0, 7 | 3 4 4 3 3 4 3 | The tonic is the third of Rast. |
| Huzam, E half-flat | 0 1 3 4 7 8 10 | 0 | 3 4 2 6 2 4 3 | No measurement of Arab practice found |
| Saba, D | 0 2 3 4 7 8 10 | 2 | 3 3 2 6 2 4 4 | Second and fourth: 150.7 and 392.6 (Maqam World), 160 and 395 [ARABIC-MAQAM]. Turkish: 167 to 172, and 417 to 423. |

The scales come from Maqam World, which covers Egypt, Palestine, Jordan, Lebanon, and Syria [MAQAMWORLD]. The steps were read from its notation, and its cents were calculated from its playback frequencies (inferred, Medium). [ALDERBI] measured one Saudi qanun player, and the Turkish values are peaks in recordings [BOZKURT]. The values 160 and 395 are sums of intervals that [ARABIC-MAQAM] quotes from Touma.

Huzam is a proposed addition to OD-31, because Maqam World calls it by far the most common maqam of the Sikah family. Bayati also has a form with semitone 9 in place of 8, Rast has one with 10 in place of 11, and one form of Saba has other notes above the octave than below it, which this table cannot hold. Intonation varies by region and performer [JINS], so the project also stores 4 user tunings, each an edited copy of a table (OD-30).

The other built-in modes need no tuning. Their semitones are general knowledge and have no source here: major 0 2 4 5 7 9 11, natural minor 0 2 3 5 7 8 10, harmonic minor 0 2 3 5 7 8 11, melodic minor 0 2 3 5 7 9 11, Dorian 0 2 3 5 7 9 10, Phrygian 0 1 3 5 7 8 10, Lydian 0 2 4 6 7 9 11, Mixolydian 0 2 4 5 7 9 10, Locrian 0 1 3 5 6 8 10, major pentatonic 0 2 4 7 9, minor pentatonic 0 3 5 7 10, and blues 0 3 5 6 7 10.

## 9. First Version and Later Stages

- M6: Clock at the internal tempo, start and stop, one looping clip per track with note values and lanes per step, step edits, live notes, `release_all`, the pitches for glide, the frozen seed, lanes that wrap, and equal temperament. Step recording also belongs here, because it is the main way to enter a melody (proposal). So does the chance of each note, which the crate already plays and a knob of the step editor changes (proposal, Section 5.8 of `docs/design/interface.md`).
- Right after M6 (OD-46): Swing, live recording, and the external clock. Micro-timing, continue, and jumps come with them (proposal).
- Note effects: The other settings of the phantom step, the seed that is not frozen, and conditions and repeats per note. Then come the effects in the order of OD-25, with bounce last.
- Arrangement: 4 clips per track, scenes, launch quantization, and key and mode per scene.
- Format: The note format is complete in M6. Until a stage exists, `vave-project` accepts only the neutral value of its fields.
- Parallel work: The modules `counts`, `time`, `note`, and `event` come first. Then `sync`, `song`, `sounding`, `tuning`, and one file per effect can be written side by side. `player` and `record` join them.

## 10. Interface

No function allocates or panics, and the crate forbids unsafe code. `Song` holds the clips, scenes, user tunings, and the seed. It changes only through `apply(&mut self, edit: &Edit) -> Result<(), EditError>`, `change_patch`, an undo or a redo of `History`, and later recording and the draw of a new seed. With the draw, `next_block` takes the song as `&mut`.

```rust
impl Sequencer {
    pub fn command(&mut self, command: Command);
    pub fn clock_message(&mut self, message: ClockMessage, arrival: Frames);
    pub fn note_on(&mut self, track: TrackIndex, note: LiveNote, arrival: Frames) -> Result<(), InboxFull>;
    pub fn note_off(&mut self, source: NoteSource, arrival: Frames) -> Result<(), InboxFull>;
    pub fn set_modulation(&mut self, track: TrackIndex, sums: &EffectModulation);
    pub fn release_all(&mut self, track: TrackIndex);
    pub fn resend_lanes(&mut self, track: TrackIndex);
    pub fn reset(&mut self);
    pub fn next_block(&mut self, song: &Song, patches: &[Patch; TRACKS], output: &mut BlockOutput);
    pub fn status(&self, patches: &[Patch; TRACKS]) -> Status;
}
```

- `Command` covers transport, tempo, launches, fill, and recording. `LiveNote` holds the pitch, the level, and a `NoteSource`, which is a key or a MIDI channel and note.
- A live note plays one block after its arrival, at the same frame of the block. One that arrived before the last block gets frame 0, and one that seems to arrive after the end of that block gets the last frame. Every message is therefore handled in the next block, and a wrong arrival time cannot hold back the others.
- A new note of a source ends the older one, also when the track refuses the new one, because the key was pressed again.
- After loading a song, the firmware calls `reset`. It stops playback, calls `release_all` for every track, sets both positions to 0, and forgets launches, the recording cursor, and the external clock.
- Whenever the firmware sends a whole patch to a track, it calls `resend_lanes` for that track before the `next_block` whose job carries the patch. That call of `next_block` already reads the new `Patch`, and CPU1 loads it before the events of the block.
- `Frames` counts from the first frame of the first block, and neither a start nor `reset` changes it. A message that arrived before the one that was passed before it plays with that one.
- Per block, the firmware passes at most 32 note messages, 16 commands, and 8 clock messages, and keeps the rest in its queue. The crate refuses a note message beyond 32, so the firmware can pass it again and no end is lost. Per track, the crate scans the at most 128 notes of a clip once for each step, at most one step per pulse. An edit and a launch add one scan each. The shortest step lasts 80 pulses and a block at most 14, so an ordinary block scans for one step. A pulse also looks at the 16 sounding notes and their repeats, and a block at 48 waiting and 16 held notes. A clip change, an edit, or a jump also searches 8 lanes of at most 64 steps. Any other block searches only the lanes whose segment ends.
- The firmware also applies the seed and the lane changes of the output to its own `Patch` of each track, so the copies on both cores stay equal.
- This design uses three functions that `docs/design/modulation.md` specifies: `hash`, `start_clip` with an origin, and `TrackModulation::modulation`, the sum of the modulation of a parameter without its base value and lane.

## 11. Host Tests

- Clock: 1 hour at each of 20 tempos, and with random tempo changes, equals exact 128-bit arithmetic, also for pulses first reached at frame 128. The fraction of `SongPosition` is exact to 6 units.
- Swing: for random clips, grids, and amounts, each note gets the step, the micro-timing, and the length that a simple model gives, and the order of the notes stays. The model finds the pair and the nearest step by trying them all. A refused swing changes nothing, also in the history, and one undo takes back a swing. If the micro-timing of notes changes at random while the clip plays, or moves through its range by a few units per block, each note plays once and in order.
- External clock, 60 to 180 BPM, with independent errors spread evenly from -1 to 1 ms: after 4 quarter notes, the tempo is right to 0.5% and the phase to 2 ms in 99.9% of 10,000 runs. By calculation, 0.5% is 4.3 standard deviations of the slope at 180 BPM. The phase limit is a target.
- Hanging notes, in 10,000 random sequences of 1,000 operations, which `just test-host-long` runs, and 100 of them in `just test-host` (keys, MIDI, clip changes, jumps, stops, edits, effect changes): each start has exactly one later end once `release_all` has run, and then no note sounds. Named cases are triads on C and E in one step, 8 notes on one step with chords of 4, a key pressed and released between two blocks, a note shorter than a tick, a source that starts twice without an end, also on two tracks, a 17th held note with latch on, and `release_all` between two arriving notes.
- Output: after `release_all` and after a second stop, with keys held and the arpeggiator on, 100 later blocks start no note. Full tables and dense clips on all tracks lose no end. A busy track leaves the starts of the others unchanged, and a refused note steals none.
- Automation: with random edits, launches, and tempos, the engine follows the lanes of the song in each tick, and no lane gets more than two segments in a block. After `reset` and any other command in the same block, each parameter is back at its base value. A `load` in any block, also around a launch and a stop, with the lanes of the clip, those of the next one, or none, leaves the values of the lanes as they are without it.
- Modulation: a held value changes in the tick of its step, also if the note comes earlier or later, a segment reaches its keyframe to within one tick after a tempo change, and a modulator that restarts with the clip has the same phase after a jump as after playing from the start.
- Phantom step: for each setting and interpolation, every pass gives the same values, and an own value is reached at the end of the clip, both to within one tick. Cases are one automated step, a first automated step after step 1, a jump, and legato into the middle of a segment.
- Glide: single notes, chords of different sizes with and without strum, an arpeggio, and a ratchet get the pitches of Section 7.4. A change of tuning moves no sounding note.
- Launches and landings: no note of the old clip whose step lies at or after the launch plays early. A jump moves a waiting launch. After a start, a jump, and a launch with legato, a note whose early time lies before the landing and whose step does not plays once, at the landing. After a stop and a continue between its early time and its step, it does not play again.
- Micro-timing and repeats: with random clips, lengths of a step, tempos, launches, and launches that are taken back, every start and every end lies in the frame, and has the level and the count, that a simple model gives. The model lists all notes of a pass with exact fractions and reads no block by block state. With random edits and commands, each start still has one end.
- Status: in every block of clips with different lengths and step lengths, the step is the one whose notes played last, and the part of the clip that has passed agrees with exact arithmetic. The pulses until a launch lead to the frame in which the clip starts. With random keys, modes, patches, lanes, and launches, a pitch plays the note that the status named before.
- Launches that are taken back: the track plays on as if there had been no launch, also after a start, between a scene and a launch on one track, and while playback is stopped.
- Split notes: the two parts sound from the first frame of the note to its last one, for each pair of steps, across the end of the clip, and while the note sounds. A refused split changes nothing.
- Undo: with random edits, steps, undos, and redos, the song equals a copy from the same border of a step in everything that it shows, also with full pools and a full ring. A step that is full takes no further change, and an undo then brings back all of it. While clips play, a song after an undo gives the same events as the copy.
- Seed: with a frozen seed, two runs give the same events, also with live notes in one of them. Equal clips on two tracks, or in two places of a track, give different values, also for the modulators. A seed that is not frozen changes at each start, and freezing it repeats the last run.
- Chance and recording: for 100 fixed seeds, of which `just test-host` runs one, 50% plays from 48 to 52% of 10,000 passes. Without quantization, a recorded note plays within 1/512 of a step plus 1 pulse of the key press.
- Pools and input: each chunk has one owner or is free, a refused edit changes nothing, and corrupt clips, scenes, and MIDI messages never panic. The tables give the steps of Section 8 to 0.1 cent.

## 12. Open Questions

1. What does a block cost on CPU0, and how exact are the arrival frames of MIDI messages? A measurement in M5 can answer both. The table gives instruction counts and estimated cycles for `next_block`. They were counted in the emulator on 2026-12-25, in the image `vave-dsp-check`, which has the optimization of the firmware. The cycles use the calibrated costs of `just device-cost`, and a block has 928,000 of them at 320 MHz.

| Block | Median instructions | Largest | Cycles of the largest | Share of a block |
| --- | --- | --- | --- | --- |
| 4 clips play, with 8 lanes each and 8 notes on every eighth step. The largest is a block in which a step starts. | 21,500 | 45,500 | 107,000 | 12% |
| The first block, which starts these clips, 32 notes, and 32 lanes | | 91,300 | 224,000 | 24% |
| In each block, every track changes its clip, the tempo changes, and 32 live notes arrive | 180,700 | 181,600 | 452,000 | 49% |
| In each block, the tempo and a lane of each track change, and 32 live notes arrive. 8 lanes have values on the first and the last of 64 steps, and 8 notes lie on each step. | 145,300 | 194,600 | 481,000 | 52% |
| The same with values on every step of a clip of 16 thirty-second triplets | 139,000 | 208,500 | 519,000 | 56% |
| At 300 BPM, 8 notes of 8 repeats each lie on every thirty-second triplet of 4 clips, and 32 live notes arrive in every second block. The largest is the first block. | 86,200 | 130,200 | 337,000 | 36% |
| The same blocks without the live notes | 39,100 | 92,500 | 239,000 | 26% |
| At 300 BPM, two steps meet: the 8 notes of each even thirty-second triplet are late, those of each odd one are early, and all have pulses of their own and 8 repeats. The clips have 8 lanes with a value on every step, and 32 live notes arrive in each block. | 98,200 | 182,300 | 455,000 | 49% |
| The same, while the tempo and a lane of each track change in each block | 136,600 | 212,400 | 530,000 | 57% |
| The same without the repeats | 136,600 | 213,600 | 536,000 | 58% |
| The 8 notes of each step share a pulse, just before that of the next step, are degrees of a mode, and repeat 8 times within 8 pulses. The clips have 15 steps, and the rest is as before. | 136,200 | 231,000 | 580,000 | 62% |
| The same with fixed notes outside the mode, which share two pulses for each step, repeat within 9 pulses, and play in every second pass. The clips have 16 steps, and lanes give the key, the mode, and the tuning on each of them. | 148,400 | 260,400 | 652,000 | 70% |

The most expensive block known needs 655,000 cycles, or 71%, which is below the aim of 75%. It belongs to the last song with high degrees in place of the fixed notes. A search over 144 variants of that song found it. They varied the kind and the height of the pitches, the timing, the length, the repeats, the conditions, the number of steps, the lanes, the mode, the tuning, launches, and the live notes. A song that needs more can exist, because the search was not complete.

The note effects take a large part of this work, because the notes of several steps can start in one block, and each of them has to know the key and the tuning at its step. A track therefore computes them once for each step and block. Before it did, the most expensive block took 1,198,000 cycles, which is more than a block has. The nearest note of a mode comes from a table for the same reason. While each fixed note outside the mode searched it, such a song needed at least 730,000 cycles. A limit on the notes in a block, with the rest in the next one, is not needed.

`status` and the edits run outside `next_block`. They were counted in the same way on 2026-12-25, and the split on 2026-12-24, and the cycles use the calibrated costs of `just device-cost`, so they are estimates too:

| Call | Largest number of instructions | Cycles | Share of a block |
| --- | --- | --- | --- |
| `status`, with 4 clips | 1,809 | 4,263 | 0.5% |
| `Edit::Split`, in a clip that has 126 notes afterwards | 33,200 | 93,700 | 10% |

The stack frame of `status` has 248 bytes. The deepest path of a split without the history takes 1,140 bytes, and the frame of `next_block` has 704 (read from the code of the same image).

The owner answers the other questions. Questions 2 and 3 concern the undo of Section 6.3. The crate leaves the rules for a gesture and the controls to the interface. If the first undo has to include the knobs of the sound, `record` takes their values, but the code that finds and sends them is still missing:

2. Is it acceptable that the first undo covers only clips, scenes, tunings, and the seed, or does it have to include the knobs of the sound from the start?
3. Is one gesture one step, as Section 6.3 describes it, with a pause of 1 s between two turns of the same knob?
4. Answered by OD-116, which also gives the controls for undo and redo.
5. If a chord has more notes than a synthesizer track with several voices can play, which notes are lost? The crate loses the higher ones (Section 3.5), and Section 3 of `docs/design/architecture.md` proposes the rule of OD-117 instead. For a sound with one voice, OD-117 has decided this. The crate plays the lowest note there, so it has to change, and for the last note played it needs the order in which the notes were added, which no project stores. A drum kit loses the hits with the lower numbers. Is that right?

The owner decides the next one by ear, once micro-timing and repeats play in the simulation. Section 4.1 describes what the crate does until then:

6. Micro-timing and repeats:
   - Should a value locked on a step reach the instrument together with an early note, and not only at the step? The same question arises for a note that a swing has moved.
   - Does the level of repeats fall and rise as wanted, now that it ends 24 dB lower (OD-122)?
   - After a launch, should an early note on the first step start with the new clip, or stay silent in the first pass?

The simulation does not let the owner hear all of this. Its editor sets a timing of at most a quarter of a step and the number of repeats, so these need a control first:

- a level of repeats that falls or rises, because its repeats all keep the level of the note
- a timing of more than a quarter of a step
- a value locked on a step
- swing

The owner also answers these questions on the swing and the effects of a drum track:

7. Swing (Section 3.2):
   - A hi-hat with the same sound on every sixteenth can swing eighths only up to 62%. Is this limit acceptable? Above it, two equal notes would need the same step, and the edit is refused.
   - Shall the lanes move with the notes? They stay straight, because a lane has at most one value per step and no micro-timing.
   - What does the interface look like? The owner wants to think about this later.
8. Which note effects shall each drum hit have for itself? The owner wishes on 2026-12-24: "ideally, we can have different note fx per drum instrument". Nothing of this exists. These figures are estimates by calculation:
   - All rhythm effects of OD-33 per hit, with one latch per track, take about 14 parameters per hit, or 113 per track. The place for note effects has 36. The values take about 154 bytes more per track in each copy of a `Patch`, and 616 bytes more in the largest project. Returning their modulation takes about 1.2 KiB more RAM for 4 tracks. A clip still has 8 lanes.
   - Reading them for 8 hits that start together could take up to 45,000 cycles per drum track. With 4 drum tracks, the most expensive block would then need more than 75% of its time. A decision needs a measurement.
   - A cheaper version gives each hit 4 values, for example a kind of repeat, its count or rate, the chance, and the variation. With the latch, that makes 33 parameters, which fit in the present place.

## 13. Security Considerations

The attacker supplies a crafted project or sends MIDI. Neither may cause a panic, unbounded work, or a note that cannot be stopped. The update path and the hardware are out of scope.

- `vave-project` checks lengths, versions, counts, and checksums. The constructors of `vave-seq` check every value and index, and that no two clips share a chunk or a page.
- The limits of Sections 3.5, 4, 7.2, and 10 bound every loop. An external tempo is limited to 20 to 300 BPM, and a flood of notes ends the oldest ones.
- The crate has no build script and depends only on `vave-mod`. A sender of valid MIDI can still play unwanted notes, and that risk remains.

## 14. Operational Considerations

The crate has no Cargo features and supports the host and the device. A full list or table drops or ends notes and raises a counter, such as `refused_starts` for the starts of a block and `stolen_notes` for the table of sounding notes. A full pool refuses the edit, and a lost external clock stops playback.

## 15. References

All pages were read on 2026-12-23. The entries that start with BITWIG are pages of the Bitwig Studio User Guide.

- [ALDERBI] Al-Derbi, M., and Al Matani, A., "A frequency-based comparative analysis of Arabic maqamat and the Western equal-tempered system", Rast Musicology Journal, 2026, <https://dergipark.org.tr/en/download/article-file/5923425>.
- [ARAB-TONE], [ARABIC-MAQAM], [JINS] Wikipedia, <https://en.wikipedia.org/wiki/Arab_tone_system>, <https://en.wikipedia.org/wiki/Arabic_maqam>, and <https://en.wikipedia.org/wiki/Jins>.
- [BITWIG-GROOVE], [BITWIG-SEED] <https://www.bitwig.com/userguide/latest/the_window_menus_transport_area> and <https://www.bitwig.com/userguide/latest/the_inspector_panel_on_arranger_clips>. [BITWIG-LAUNCH], [BITWIG-PANEL] <https://www.bitwig.com/userguide/latest/triggering_launcher_clips_0> and <https://www.bitwig.com/userguide/latest/the_project_panel>. [BITWIG-NOTEFX], [BITWIG-OPERATORS] <https://www.bitwig.com/userguide/latest/note_fx> and <https://www.bitwig.com/userguide/latest/operators>.
- [BOZKURT] Bozkurt, B., and others, "Weighing Diverse Theoretical Models on Turkish Maqam Music Against Pitch Measurements", Journal of New Music Research, 2009, <https://avesis.metu.edu.tr/publication/details/9836ab43-8721-4454-8820-e910f3d666b3/oai/document.pdf>.
- [MAQAMWORLD] Farraj, J., "Maqam World", <https://www.maqamworld.com/en/index.php>, with a page for each maqam.
- [MIDI], [MIDI-SYNC] MIDI Association, "Summary of MIDI 1.0 Messages", <https://midi.org/summary-of-midi-1-0-messages>, and a third-party explanation, <http://midi.teragonaudio.com/tech/midispec/seq.htm>.
