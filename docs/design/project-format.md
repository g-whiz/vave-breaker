# Project Format

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-23 |
| Applies to | The portable crate `vave-project`: the stored project, its versions, its validation, and the project store |

## Abstract

A project is stored as a header of fixed layout and a body of tagged sections, each with its length. The body of the largest project takes 14,124 bytes, so 4 projects and one free place fit in 80 KiB. The firmware saves only when the user asks for it. A save writes to a free place, then programs the header, and then confirms it on a page of its own, so a power cut leaves the old project or the new one. A load checks every byte before it changes the open project, and refuses a project as a whole.

## 1. Introduction

The owner decided on a project format that runs on the host (OD-2), 4 projects (OD-58), saving only on request and while playback is stopped (OD-18, OD-59), a list of projects at power-on (OD-60), and names for projects only (OD-61). The owner also decided what a project holds: 4 tracks (OD-4), 4 clips per track (OD-37), 4 scenes (OD-32, OD-56), notes with three values (OD-16), lanes with a phantom step (OD-15, OD-41), 4 modulators (OD-55), 32 connections, and 4 macros per track (OD-43), 3 inserts and shared sends (OD-6), a mixer and a master chain (OD-9), user tunings (OD-30) that each track selects (OD-45), and one random seed, frozen by default (OD-40).

Everything else here is a proposal. Section 3 of `docs/design/architecture.md` holds the decisions, and its Section 5 the proposals cited as PROP.

These are out of scope: the instruments and effects themselves (`vave-engine`, specified in `docs/design/engine.md`), the code that erases and programs flash (`vave-hal`), the content of the sample area, settings of the unit that belong to no project, and the layout of the screens.

## 2. Terminology

Section 2 of `docs/design/architecture.md` defines track, clip, scene, insert, and send. Section 2 of `docs/design/modulation.md` defines module, slot, connection, lane, and normalized value, and Section 2 of `docs/design/sequencer.md` defines phantom step.

- project slot: One of the 4 numbered places in which the user keeps a project. The word slot alone means a modulator slot.
- flash place: One of 5 ranges of 16 KiB in the store. It holds at most one copy of one project.
- store: The flash range for projects (Section 9.2 of `docs/design/device-access.md`).
- sector: 4 KiB, the unit of erasing.
- page: 256 bytes, the unit in which this crate programs flash.
- header: The first 40 bytes of a flash place. A copy exists only if its header is valid.
- confirmation: 12 bytes on the second page of a flash place. They are written after the header has been read back, so they show that the header is complete.
- deletion mark: A copy without a body, which says that its project slot is empty.
- body: The sections of a project, which start at byte 512 of the flash place.
- section: A part of the body with an identifier and a length. A record is one entry of a section.
- sequence number: A counter in the header that says which of two copies of a project is newer.
- weak bit: A bit that an interrupted erase or program leaves between 0 and 1, so that it can read differently each time.
- catalogue: The table of all modules that the firmware knows, which the firmware passes to this crate.
- open project: The project in RAM.

## 3. Content of a Project

### 3.1. The Open Project

The type `Project` holds everything that a save writes and a load fills:

| Part | Type | Content |
| --- | --- | --- |
| Name | `ProjectName`, new | At most 12 characters (Section 5.2) |
| Clips, scenes, user tunings, seed | `Song` of `vave-seq` | 16 clips with their notes and lanes, 4 scenes, 4 user tunings, and the seed |
| Sound of each track | 4 x `Patch` of `vave-mod` | The modules in their places (instrument, 3 inserts, note effects, and channel) with the base value of each parameter, 4 slots, and 32 connections. The channel holds the mixer settings, the send levels, and the 4 macros. The note effects hold the tuning, the key, and the mode of the track. |
| Settings | `Settings`, new | Tempo, swing grid and share, key and mode of the project, and launch quantization |
| Shared modules | 8 x `SharedModule`, new | The mixer with the send effects, and later the master chain, as modules with up to 12 parameters each |

`Settings` is needed because `Song` does not hold these values. `Sequencer` takes them as commands, and its status returns the tempo, the swing, and the launch quantization, but the key and mode only as they apply to a track. After a load, the firmware calls `Sequencer::reset` and then sends the settings as commands.

`Patch` describes one track and has no place for a send effect or the master chain. `SharedModule` therefore holds a `ModuleDescriptor` and 12 values. It moves to `vave-engine` if that crate needs the same type.

These are not stored: the lanes in a `Patch`, which come from the playing clip, the seed of a `Patch`, which follows from the seed of the project, the place in the song, playing and waiting clips, and held notes.

### 3.2. What the Engine Supplies

This document does not choose instruments, effects, or parameters. It needs the following from `vave-engine` (`docs/design/engine.md`):

1. One `ModuleDescriptor` for each instrument, insert, set of note effects, and channel, and for each module in a shared place. `vave-seq` already has `MELODIC_EFFECTS`.
2. A kind number that is never used again in the same place, and a parameter number from 0 to 254 that is never used again in the same kind (Section 3 of `docs/design/modulation.md`). Numbers start at 0 and leave gaps only for planned parameters, because each unused number below the highest one costs 2 bytes.
3. The meaning of each of the 8 shared places. Section 8.2 of `docs/design/engine.md` defines it, and in the first version only place 0 is in use.
4. For each instrument, the number of tracks that may use it: 1 for the break sampler (OD-49), 2 for the drum kit (OD-52), and 4 for the others. The firmware builds the catalogue with the constants `BREAK_TRACKS` and `DRUM_TRACKS` of `vave-engine`, and this crate checks them in each load and save.
5. For each parameter that is added later, a default that leaves the sound of older projects as it was.
6. A way to give CPU1 a whole `Patch` while the audio is silent, because a load replaces the `Patch` of every track.
7. A defined behaviour for an empty place, and for a note that names no hit or slice.
8. Later, the identity of the samples that a break sampler or a drum kit uses. Question 5 in Section 10 of `docs/design/architecture.md` has to be answered first. Section identifiers `0x15`, `0x25`, `0x35`, and `0x45` are reserved for it.

The first version stores only the value of each `Sample` parameter, which is `Off` or a number from 1 to 64 (Section 7.2 of `docs/design/engine.md`). If the sample set on the unit changes, the project opens without a warning and plays whatever recording now has that number. A number without a recording is silent. In the drum kit, the parameter can also be `Noise`, with the index 65, which needs no recording (OD-63).

### 3.3. Features That Come Later

| Feature | Place in the format |
| --- | --- |
| Micro-timing, note repeats | Fields of the 12 bytes of a note. Only the neutral value is accepted until the sequencer plays them (Section 9 of `docs/design/sequencer.md`). |
| Seed that is not frozen (OD-40) | A field of the settings, under the same rule |
| Other note effects (OD-25, OD-26, OD-33) | New parameter numbers in the note effects of the track, or a new kind for drums and breaks |
| Adjustable glide curve (OD-47), sidechain source (OD-9, OD-44), time-stretch (OD-11) | New parameter numbers |
| FM, wavetable, and physical modelling (OD-13, OD-57), other inserts and filters (OD-7, OD-8) | New kinds in the catalogue |
| Envelope follower (OD-44) and other modulators | A new `ModulatorKind` with its number |
| More clips or scenes (OD-37) | Their numbers have room in the records. The size has to be calculated again. |
| Sample references, slice points, wavetables | The reserved section of each track |
| Interface modes, performance effects (OD-34) | A new section |

Tracks, clips, and scenes have no names (OD-61). The screen shows the instrument of a track and the number of a clip or a scene.

## 4. Sizes

The largest body follows from the counts in `vave-seq` and `vave-mod`, with 4 slots per track (OD-55), and from the records of Section 5.4. It assumes that every slot holds the step modulator, and that every module stores as many values as its place allows parameters. The second assumption holds while each parameter number is below that count, as in all tables of `docs/design/engine.md`. `Catalogue::new` calculates the size from the actual numbers.

| Part | Arithmetic | Largest | Typical |
| --- | --- | --- | --- |
| Settings | 12 | 12 | 12 |
| Shared modules | 8 x (3 + 12 x 2) | 216 | 27 |
| User tunings | 4 x (1 + 12 x 2) | 100 | 0 |
| Scenes | 4 x 7 | 28 | 28 |
| Modules of the tracks | 4 x ((3 + 128 x 2) + 3 x (3 + 12 x 2) + (3 + 36 x 2) + (3 + 8 x 2)) | 1,736 | 544 |
| Slots | 4 x 4 x (4 + 8 x 2 + 1 + 16 x 2) | 848 | 272 |
| Connections | 4 x 32 x 7 | 896 | 224 |
| Clip records | 16 x 6 | 96 | 48 |
| Notes | 512 x 12 | 6,144 | 1,536 |
| Lane records | 16 x 8 x 15 | 1,920 | 240 |
| Lane values | 64 x 16 x 2 | 2,048 | 256 |
| Section headers | 20 x 4 | 80 | 76 |
| Body | | 14,124 | 3,263 |
| Flash place, with 512 bytes for the pages of the header and the confirmation | | 14,636 | 3,775 |

The typical project is an assumption, because no project exists yet. Its modules are those of `docs/design/engine.md`:

- A break sampler with 8 values, a drum kit with 127, and 2 synthesizers with 21 each. Each track has a filter with 4 values, a distortion with 3, and a channel with 8. The synthesizer tracks also have the 4 values of `MELODIC_EFFECTS`.
- 2 LFOs, 2 envelopes, and 8 connections per track.
- 8 clips in all, each with 16 notes and 2 lanes of 8 values.
- The mixer with 12 values, and no user tuning.

The drum kit is the largest module of the first version. Its numbers go up to 126 and have 6 gaps, so its record takes 3 + 127 x 2 = 257 bytes for 121 parameters.

A flash place has 4 sectors, which is 16,384 bytes, so its body can take 15,872. The largest body leaves 1,748 bytes. The name is in the header page and takes none of them. A flash place of 3 sectors would be too small, because its body could take only 11,776 bytes.

The store has 5 flash places, for 4 projects (OD-58) and 1 free place. That is 20 sectors, or 80 KiB. A typical project fits in one sector. Section 7.2 of `docs/design/architecture.md` proposes a use for the other 16 KiB of the 96 KiB that were planned before.

If later counts exceed 15,872 bytes, these are the options, in the order in which this document recommends them:

1. Smaller pools or fewer parameters.
2. Flash places of several sizes, chosen per save. This stores more small projects, but whether a save fits then depends on the other projects.
3. A larger store at the cost of samples or code. Five flash places of 5 sectors take 100 KiB. This changes the allow-list in Section 9.2 of `docs/design/device-access.md`, so the owner decides.
4. Fewer projects. Four flash places of 5 sectors take 80 KiB and hold 3 projects.

In RAM, `Project` takes about 14 KiB on the device: 10,240 bytes for `Song`, 4 x 944 for the `Patch` of each track, and about 260 for the rest. Saving and loading also need one `Patch` for checks and one page of 256 bytes.

No buffer holds a whole project, so most of the room that Section 4 of `docs/design/sequencer.md` leaves free in the 48 KiB of the open project stays free.

## 5. Byte Format

### 5.1. Fixed or Tagged Layout

| | Fixed layout | Tagged sections (recommended) |
| --- | --- | --- |
| Structure | Every item at a fixed offset, and empty items take their full size | Sections with an identifier and a length, which hold only what exists |
| Size of a typical project | As the largest, 4 sectors | 1 sector |
| Save time | Always that of the largest | Follows the content |
| New feature | A reserved gap, or a new layout for everything after it | A new section or a new record |
| Reading an old version | A separate copy of the whole layout | The same readers, except for the sections that changed |
| Checks | Ranges only | Ranges, lengths, and order |

Tagged sections are recommended, because many features arrive after the first version. The price is more checks on lengths and order, which Section 6 lists.

A general serialization crate such as `serde` with a binary format was the closest alternative. It was rejected because the bytes would follow the Rust types, so that a renamed or reordered field could change the format unnoticed, and because its errors do not name the section.

### 5.2. Header

All numbers in the header and the body are little-endian integers. Signed numbers use two's complement. Nothing is aligned, and no Rust structure is copied to or from flash.

| Offset | Bytes | Field |
| --- | --- | --- |
| 0 | 4 | Magic number, the ASCII characters `VBPJ` |
| 4 | 2 | Format version, from 1 |
| 6 | 1 | Project slot, 0 to 3 |
| 7 | 1 | Reserved, 0 |
| 8 | 4 | Sequence number, from 1 |
| 12 | 4 | Length of the body in bytes, 1 to 15,872, or 0 for a deletion mark |
| 16 | 4 | CRC-32 of the body |
| 20 | 12 | Name of the project, padded with 0 |
| 32 | 4 | Reserved, 0 |
| 36 | 4 | CRC-32 of the bytes 0 to 35 |

The confirmation starts at byte 256 of the flash place:

| Offset | Bytes | Field |
| --- | --- | --- |
| 256 | 4 | Magic number, the ASCII characters `VBPC` |
| 260 | 4 | The CRC-32 of the header, copied from offset 36 |
| 264 | 4 | CRC-32 of the bytes 256 to 263 |

The rest of these two pages and of the last page of the body is `0xFF`. A deletion mark has the name and the body CRC of an empty project name and an empty body, which are all 0.

The layout of the header and the confirmation never changes, so that every firmware can tell which project a copy belongs to and show its name, even when it cannot read the body. The name is therefore in the header and not in a section.

A name has 0 to 12 characters (OD-61). Allowed are the ASCII characters from `0x20`, the space, to `0x7E`, the tilde, as in the names of parameters (proposal). The first and the last character are not spaces, because the screen would not show them. Only bytes of 0 follow the last character. A project without a name appears with its number. Two projects may have the same name, because the number tells them apart.

Both magic numbers contain the initials of the old project name. The rename (OD-53) may replace them, as long as version 1 is not fixed (Section 8).

The CRC-32 uses the reflected polynomial `0xEDB88320`, the start value `0xFFFFFFFF`, and a final inversion. The nine ASCII characters `123456789` give `0xCBF43926`. The crate computes it bit by bit, without a table or a new dependency.

A header is valid if its magic number and its CRC match, its version and its sequence number are not 0, its project slot is below 4, and its length lies in the range. Reserved bytes other than 0 and a name that breaks the rules leave the header valid, but a load refuses them. The list of projects then shows the number in place of the name.

A copy is confirmed if its header is valid, the magic number and the CRC of its confirmation match, and the confirmation holds the CRC of the header.

### 5.3. Sections

A section starts with its identifier (1 byte), a byte that is 0, and the length of its content (2 bytes). The sections follow each other without gaps and fill the body exactly.

Identifiers are strictly ascending, so none appears twice. The upper four bits are 0 for the project and 1 to 4 for tracks 0 to 3.

| Identifier | Section | If it is missing |
| --- | --- | --- |
| `0x01` | Settings | The project is refused |
| `0x02` | Shared modules | All shared places are empty |
| `0x03` | User tunings | All are equal temperament |
| `0x04` | Scenes | No scene changes anything |
| `0x11`, `0x21`, `0x31`, `0x41` | Modules of a track | All places are empty |
| `0x12`, `0x22`, `0x32`, `0x42` | Slots of a track | All slots are empty |
| `0x13`, `0x23`, `0x33`, `0x43` | Connections of a track | There are none |
| `0x14`, `0x24`, `0x34`, `0x44` | Clips of a track | All clips are empty |
| `0x15`, `0x25`, `0x35`, `0x45` | Reserved for samples and other data of the instrument | |

The order lets one pass check a track: a slot is known before a connection reads it, and a module before a lane moves its parameter.

A firmware refuses a project that has an unknown or a reserved section, or a newer format version. It does not skip the section, because the next save would then delete the data without telling the user. The copy in flash stays as it is, and a newer firmware can still open it.

### 5.4. Records

Each record starts with its number, and the numbers in a section are strictly ascending. The writer leaves out empty items, and it writes no section without records. Equal projects therefore give equal bytes.

| Section | Record | Bytes |
| --- | --- | --- |
| Settings | One record without a number: tempo in 0.01 BPM (2), swing grid (1), swing share (1), key (1), mode (1), launch quantization (1), seed (4), seed mode (1) | 12 |
| Shared modules | Shared place 0 to 7 (1), kind (1), count n (1), n values (2 each) | 3 + 2 n |
| User tunings | Number 0 to 3 (1), 12 offsets in 0.1 cent (2 each) | 25 |
| Scenes | Number 0 to 3 (1), a launch per track (4), key plus 1 or 0 for none (1), mode or 0 without a key (1) | 7 |
| Modules | Place (1), kind (1), count n (1), n values (2 each) | 3 + 2 n |
| Slots | Slot 0 to 3 (1), kind (1), scope (1), count n (1), n values (2 each). The step modulator adds the number of steps, 16 (1), and an amount per step (2 each). | 4 + 2 n, or 37 + 2 n |
| Connections | Number 0 to 31 (1), source (1), scaling source or 0 (1), place of the target (1), parameter number of the target (1), amount (2) | 7 |
| Clips | Clip 0 to 3 (1), steps (1), step length (1), swing (1), number of notes (1), number of lanes (1), then the notes and the lanes | 6 + notes + lanes |
| Note, in a clip | The 12 bytes of `Note::to_bytes`, in ascending order of step and then pitch byte | 12 |
| Lane, in a clip | Lane 0 to 7 (1), place (1), parameter number (1), interpolation (1), phantom step (1), its own value or 0 (2), a bit per step (8), a value for each set bit in ascending order (2 each) | 15 + 2 per value |

- A clip that is missing has 16 steps of a sixteenth note, follows the swing, and is empty, as after `Edit::Clear`.
- In the step bits of a lane, bit s modulo 8 of byte s / 8 stands for step s. Notes and values after the last step of a clip are stored too, because the `Song` keeps them.
- The pitch byte holds a note or a scale degree, and the next byte of the note the fine offset, as PROP-13 asks.
- The count n of a module is its highest parameter number plus 1. The value at place i belongs to parameter number i. A number that the module does not have holds `0xFFFF`, which no value uses.
- The order of the notes in a clip has no meaning in `Song`, so sorting them loses nothing.

### 5.5. Codes

| Field | Codes |
| --- | --- |
| Place | `0x00` instrument, `0x01` to `0x03` inserts, `0x04` note effects, `0x05` channel, `0x20` to `0x23` slots. The modules section allows only `0x00` to `0x05`. |
| Source | `0x01` note level, `0x02` key tracking, `0x03` note random, `0x10` to `0x13` macros, `0x20` to `0x23` slots |
| Kind of a slot | The number of the `ModuleKind` of its table: 0 LFO, 1 envelope, 2 steps, 3 random |
| Scope | 0 track, 1 voice |
| Launch | 0 keep, 1 stop, `0x10` to `0x13` start of clip 0 to 3 |
| Step length | 0 quarter, 1 eighth, 2 eighth triplet, 3 sixteenth, 4 sixteenth triplet, 5 thirty-second, 6 thirty-second triplet |
| Swing of a clip | 0 follows, 1 ignores |
| Swing grid | 0 eighth, 1 sixteenth |
| Interpolation | 0 hold, 1 linear, 2 smooth |
| Phantom step | 0 wrap, 1 hold, 2 own value |
| Launch quantization | 0 off, 1 sixteenth, 2 quarter, 3 one bar, 4 two bars, 5 four bars |
| Key | 0 to 11, semitones above C |
| Mode | 0 to 17, in the order of `Mode::ALL` |
| Seed mode | 0 frozen, 1 a new seed at each start of playback |

The crate writes each code with an explicit `match`, not with a cast. A new variant of an exhaustive enum then stops the compiler, and a reordered one changes nothing.

### 5.6. Parameter Values

A parameter value, a value of a lane, and the own value of a phantom step take 2 bytes. If the curve of the parameter is `Choices`, they hold the index of the entry. Otherwise they hold the steps of the `Norm`, from 0 to 32,768. An `Amount` is stored as its steps, from -16,384 to 16,384.

The index makes it possible to add entries at the end of a list. A stored `Norm` would select another entry as soon as the list has a different length, because the entry is floor(x n) for n names. The reader turns the index into a value with `Norm::for_choice`, and the writer uses `Norm::choice`. The value in RAM can change in the process, but it still selects the same entry.

The list of tunings in `MELODIC_EFFECTS` ends with the 4 user tunings. A later built-in tuning therefore comes after them, and `vave-seq`, which now expects all built-in tunings first, has to change with it.

The format holds no floating-point number, so no NaN and no infinity can be stored. A later value that needs a fraction is stored as a scaled integer.

## 6. Loading and Validation

The stored bytes are untrusted even when their CRC is right, because anyone can compute a CRC. A load has two passes over the bytes in flash:

1. The check reads the whole body and changes nothing in the open project. It builds the `Patch` of one track at a time in a scratch `Patch` that the caller lends, and it counts notes, chunks, and pages.
2. The transfer empties the open project and applies the same records to it. It uses `PatchChange` for the patches and `Edit` for the song.

A project that the check refuses therefore leaves the open project as it was. The second pass makes the same checks. If it fails, because flash returned different bytes than before, the open project is left empty and the load returns `Unstable`.

The alternative of decoding straight into the open project needs no scratch memory. It was rejected because a refused project would then cost the user the one that is open.

| Item | Checks before use |
| --- | --- |
| Header | Section 5.2, a known version, the reserved bytes, each character of the name, and the CRC of the body |
| Section | Room for its header, a known identifier in ascending order, a length within the body, and content that ends exactly at that length |
| Record | Room for each field before it is read, and a number in range and above the last one |
| Number | The constructor of its type, such as `Tempo::new`, `Norm::new`, `TuningOffset::new`, or `Note::from_bytes`. An unknown code is refused. A field with no meaning, such as the own value of a phantom step that wraps, has to be 0. |
| Module | The catalogue has the kind for this place. Each number whose value is not `0xFFFF` exists in it. No instrument is on more tracks than it allows. |
| Slot | The number is 0 to 3, the kind exists, and the step modulator has 16 steps. |
| Connection | `Patch::apply` accepts it, which checks the target, the slot order, and the 16 connections per voice |
| Clip | At most 128 notes, 8 per step, and 8 lanes |
| Lane | The parameter exists and is not `Fixed`, and no other lane of the clip moves it. `Song` does not check the first two, so this crate does. |
| Pools | All clips together take at most 64 note chunks and 64 lane pages. A clip with n notes takes n / 8 chunks, rounded up. A lane takes a page for each group of 16 steps with a value. |
| Later features | Micro-timing, repeats, and the seed mode have their neutral values: 0, `Repeats::ONCE`, and frozen |

A parameter that the project does not name takes its default. Every loop is bounded by the length of the body, which is at most 15,872 bytes, or by a count of `vave-seq` or `vave-mod`. No function allocates, recurses, or panics.

`LoadError` holds a fault, the section, and the offset in the body, so the screen and a test can name the place. These are the faults:

| Fault | Meaning |
| --- | --- |
| `EmptySlot` | The project slot has no project |
| `Damaged` | The header is valid, and no copy of the project has a body with the right CRC |
| `NewerVersion` | A newer firmware wrote the project |
| `Header` | A reserved byte is not 0 |
| `Name` | The name has a character that is not allowed, a space at its start or end, or a byte other than 0 after its end |
| `Truncated` | A section or a record ends too early |
| `TrailingBytes` | A section is longer than its records |
| `UnknownSection`, `MissingSection` | An identifier that this version does not have, or no settings |
| `Order` | A section or a record is out of order or appears twice |
| `Range` | A number or a code lies outside its range |
| `UnknownModule`, `UnknownParameter` | This firmware does not have the kind of the module or slot, or the parameter number |
| `TooManyTracks` | An instrument is on more tracks than it allows |
| `RefusedModule`, `RefusedSlot`, `RefusedConnection`, `RefusedLane` | The item breaks a rule of `Patch` or of the lanes |
| `PoolFull` | The notes or the lane values do not fit in the pools |
| `StepFull` | More than 8 notes are on a step |
| `LaterFeature` | A field has a value that this firmware does not support yet |
| `Unstable` | The two passes read different bytes |

The first version does not check samples, because it stores only their numbers (Section 3.2). Once the section for samples exists, a project that needs a sample that the unit does not have is refused, and the screen names the sample (proposal). The fault `MissingSample` comes with it. Projects without that section keep the meaning of the bare numbers.

## 7. Project Store

### 7.1. Copies

| Method | Flash for 4 projects of up to 4 sectors | Assessment |
| --- | --- | --- |
| Two fixed copies per project | 32 sectors | 128 KiB, more than the 96 KiB planned at first |
| A log of changes | Depends on the edits | A load has to replay the changes, and a full log has to be compacted, which can also be interrupted |
| One free place that all projects share (recommended) | 20 sectors | One write path and no compaction |

A copy is intact if its header is valid and its body has the right CRC. A deletion mark is a copy too, and its body is empty. Each place is in one of four states:

- Current: It is the newest confirmed copy among the intact ones of its project slot. If none of them is confirmed, it is the newest one.
- Damaged: Its project slot has no intact copy, and this one is the newest with a valid header. It stays until the user deletes or replaces the project.
- Kept: Its project slot has a current copy, and this one is the newest confirmed copy of the slot that is newer than the current one. Its body is damaged, perhaps only for a time (Section 7.4). For a save or a deletion of the same slot, it counts as free.
- Free: Everything else, such as a blank place, an unfinished copy, or an older copy.

Each of the 4 project slots has at most one place that is current or damaged. At least one of the 5 places is therefore free, unless a damaged newer copy is kept. The newest copy is the one with the highest sequence number.

If two copies have the same sequence number, the one in the lower place counts as newer.

### 7.2. Order of a Save

The firmware saves only when the user asks for it. Stopping playback never saves (OD-59), so changes that were not saved are lost when the unit is switched off.

A save runs only while playback is stopped and the output is muted, because a plain erase of a sector keeps interrupts off for 17 to 18 ms (Section 4.2 of `docs/research/hardware.md`). The crate cannot check this.

`Store::save` prepares the save and writes nothing. It first reads the states of all places again. Then it borrows the project and encodes it once to find its length and its CRC.

At the first write after a start or an error, `Save::step` first does the cleaning: it erases sector 0 of each free place without a valid header, one per call, even if the sector reads as blank. After each erase, it reads all places again. If an erase fails, the save goes on. If the cleaning was cut short or had an error, the next write starts it again.

Only then does `Save::step` choose the place and the sequence number. It takes the first free place after the current or damaged one of the project slot, continuing at place 0 after place 4, or the first free place of all if the project slot has neither. It passes over two kinds of places:

- A place that has failed since the start, as long as another free place has not failed.
- A place that holds a copy of any project slot, while another free place that may be chosen holds a copy of the same slot with a lower sequence number. The oldest copy of a slot is thus overwritten first, unless its place has failed.

If no place is free because one is kept, the save ends with `DamagedCopy` and the project slot of the kept copy. The firmware asks the user whether that damaged version may be replaced. After a yes, it calls `Store::save` again with this slot as `replace`, and the kept copy then counts as free.

After that, `Save::step` does one step per call:

1. Erase sector 0 of the place, which holds the old header and its confirmation.
2. Erase the other sectors that the new copy needs, in ascending order.
3. Program the pages of the body, in ascending order from byte 512.
4. Read the body back from flash. Compare its length and its CRC with those of the preparation, and run the check of Section 6 on it.
5. Program the header page.
6. Read the header page back and compare all of it.
7. Program the confirmation page.
8. Read the confirmation page back and compare all of it. The save is `Done`.

If a project slot has an intact confirmed copy, a save that ends before step 7, for whatever reason, leaves that old copy current. A save that ends during step 7 or 8 without `Done` leaves the old or the new copy current, and both are complete. After `Done`, the new copy is current.

A `Save` on which `step` was never called has no effect on flash. `Save` and `Delete` borrow the store as mutable, so only one of them can exist at a time. Otherwise a second one could write to the place that the first one chose as free.

A step erases at most one sector or programs at most one page. Between two steps, the firmware can poll USB, feed the watchdog, and draw the progress.

For each page, the encoder runs again from the start and keeps only the bytes of that page. It needs no buffer for the whole project and no encoder state between steps.

This works only if the project stays the same during the save. `Save` therefore holds a shared borrow of the `Project`, and the compiler refuses an edit until the save ends. Any difference that steps 4, 6, and 8 find is then a fault of the flash. A change counter or a second CRC would find an edit only after the writes, and the save would have to start again. The price of the borrow is that edits wait until the save ends (Section 7.7), while playback is stopped anyway.

Step 4 also ensures that a project that cannot be loaded never replaces one that can.

The sequence number is 1 more than the highest one in any valid header of the project slot, or 1 if there is none. A header counts even when its copy is damaged or unconfirmed, so an old copy that reads correctly again cannot win. At `0xFFFFFFFF`, a save returns `SequenceExhausted`. Only a crafted header gets there, and deleting the project resets the counter.

These rules protect the copies against weak bits:

- A sector is always erased before it is programmed, even when it reads as blank.
- A page is programmed at most once after an erase, as the data sheet asks (page 39 of [P25Q80H]). The next rule is the only exception.
- After an erase of sector 0 that reports an error, the store programs the header page and the confirmation page of that place with zeros, one per call, and reads them back. The old copy in the place could otherwise read as valid later. The place counts as failed even if the zeros succeed. A save that fails in step 1 ends only after the zeros. If they cannot be read back, or if power fails before them, the old copy may still come back, and this design accepts that for a save.
- The old copy is not erased after a save. It stays until another save needs its place, and until then it can replace a new copy that turns out to be damaged.
- Older copies of a project slot are erased before newer ones, except in failed places. Otherwise a newer copy with a weak confirmation could lose to a copy that is older than the one it replaced.
- The cleaning removes headers with weak bits that read as invalid. Such a header has a sequence number that the store cannot see, so a new copy could get the same one.

To limit wear, `Store::save` returns `None` and writes nothing if the store has saved this project slot since it was created, no later save or deletion in the slot has begun a step, and the name and the bytes are the same. After a start, the first save therefore always writes. Nothing else shows that a confirmation from before the start has no weak bits.

| `SaveError` | Meaning | State of flash |
| --- | --- | --- |
| `Flash` | The hardware layer reported a failure | As for a save that ends in that step |
| `Verify` | Flash does not hold what was written | As for a save that ends in that step |
| `NoGoodPlace` | As `Flash` or `Verify`, and every free place has now failed | As for a save that ends in that step |
| `DamagedCopy` | No place is free, because a damaged newer copy of the named project slot is kept | At most the cleaning has run |
| `Refused` | The check refused the project, with its `LoadError` | The old copy is current |
| `TooLarge` | The body is longer than 15,872 bytes | Nothing was written |
| `SequenceExhausted` | The slot has a copy with the number `0xFFFFFFFF` | At most the cleaning has run |

After a failed erase, program, or comparison, the store remembers the place as failed until the next start and chooses another free one if there is one. With 4 projects there is only one free place, so one bad place makes every save end with `NoGoodPlace`. A new save still tries the place again, because the fault may have been temporary. A `Save` that is dropped needs no action, because the next `Store::save` reads the places again.

The project stays open in RAM after every result. Each result has one message for the user, whose wording is a proposal:

| Result | Message |
| --- | --- |
| `Done`, or `None` from `Store::save` | Saved |
| `Flash`, `Verify`, or a dropped `Save` | Not saved. Save again before you switch off. |
| `NoGoodPlace` | Not saved. The storage has a fault. Try again, or delete another project to make room. |
| `DamagedCopy` | Not saved. The only room holds a newer, damaged version of project N. Replace it? |
| Battery too low (Section 7.3) | Not saved. The battery is low. Connect USB power, and save again when it has charged. |
| `Refused` | Not saved. The project has a fault, with the name of the fault and its place. |
| `TooLarge` | Not saved. The project is too large, so remove notes or automation. |
| `SequenceExhausted` | Not saved. Save to another project, or delete this one first. |

- To save again means to call `Store::save` for a new `Save`, which starts from the beginning. An old `Save` is never continued after an error.
- The message for `Flash` and `Verify` does not say what is stored, because after step 7 the next start may find either copy.
- The messages are the same if the project slot was damaged before. The user has confirmed the replacement (Section 7.8). After a failure before step 5, the slot still shows as damaged.
- `Refused` and `TooLarge` point to a mistake in the firmware, because `Catalogue::new` ensures that every project with modules of the catalogue fits. Saving again without an edit gives the same result.

### 7.3. Power Cuts

| Power fails | Next start |
| --- | --- |
| Before or during step 1 | The old copy is current. The place that was being erased holds a copy that is not current, or nothing valid. |
| During steps 2 to 4 | The old copy is current. The new place has no header. |
| During step 5 or 6 | The old copy is current, even if the new header reads as valid, because the new copy is not confirmed. |
| During step 7 | The new copy is current if its confirmation reads as valid, and otherwise the old one. |
| During step 8 or later | The new copy is current. |

For a project slot that has never held a copy, "the old copy" means an empty slot. If the slot has no intact confirmed copy, a cut in step 5 or later can also make the unconfirmed new copy current, because it is then the newest intact one. If its header has weak bits, a later start may not find it. The user was never told that it was saved, and the list marks it as interrupted. Other projects are never touched. A partly programmed header passes its CRC by chance in about 1 of 2^32 cases, and this design accepts that.

A cut during the cleaning changes no current copy. It hits a place without a valid header, and without an earlier interruption, that place holds no copy that could come back. The next write cleans again.

The table also holds after one interruption if weak bits read differently at each start. This rests on two assumptions, which are not proven for the chips of the FM-1:

- An erase or a program that ran to its end leaves no weak bits.
- An interrupted one leaves them only in its own sector or page. A vendor note contradicts this for other chips: after an interrupted erase, cells in the surrounding physical block may be read incorrectly, with a very low probability (Section 6.2 of [AN500]). Question 8 in Section 12 is about this.

These are the reasons:

| Weak | Why no project is lost |
| --- | --- |
| Header, from step 5 | Its confirmation page is blank, because step 7 was never reached. The copy is not confirmed, so the old copy stays current and is not free. |
| Confirmation, from step 7 | The header is sound, because step 6 found it complete. While the confirmation reads as invalid, the copy that the save was to replace is current. If it reads as valid, that old copy becomes free, but every copy of the slot that is still older is erased first. When the old copy has been erased too, the new one is the only one and is current without a confirmation. |
| Sector 0, from step 1 | It held a copy that was not current. If that copy reads as valid again, it is older than the current one, or not confirmed. |
| Other sectors, from steps 2 and 3 | No header was programmed after them. |

- After a cut in step 7, one start can find the new copy and the next one the old copy. This ends at the latest when a later save or deletion of the project is `Done`.
- After a cut in step 1, an empty project slot can show as damaged, because the header of the erased copy may still read as valid and its body not. Nothing is lost, and a deletion clears the slot.
- A failed or timed-out erase or program can leave weak bits too, so the same table applies to `Flash` and `Verify`.

After two interruptions, a project can be lost, or an older version or a deleted project can come back. An interruption is a power cut or a failed write. The usual sequence starts with a weak confirmation from step 7, and then an erase of sector 0 of another copy of the same slot is interrupted. Three properties make this gap wider than it looks:

- The weak bits have to change in a certain order between starts, but that can happen long after the second interruption.
- A completed save of another project can do the last damage, because it may erase the only sound copy.
- An older version can come back even if the project was saved without a fault between the two interruptions.

If both cuts come at a random moment of a save, the chance that the first hits step 7 and the second hits step 1 is 1.70 / 44 x 18 / 44 = 1.6% for the typical project. For the largest one, it is 1.70 / 171 x 18 / 171 = 0.10% (calculated from Section 7.7). The weak bits then still have to change in the wrong order. A low battery or a failing sector makes such interruptions repeat, so they are not independent.

Accepting this gap is a proposal. Programming the confirmation again at the next start was rejected, because an interruption of that write could weaken a sound confirmation. The firmware reduces the risk instead (proposal): it starts no save and no deletion while the battery count is below a limit. It can read the count (Section 8 of `docs/research/hardware.md`), but no measurement says which count is safe, so the limit is question 9 in Section 12. Without a reading, it saves as usual.

The rejected alternative was to load an unconfirmed copy and also keep the old one. A project slot would then hold two places, and with 4 projects no place would be free to save any of them.

### 7.4. Start and Recovery

`Store::scan` reads the 5 headers, their confirmations, and the CRC of each body with a valid header, and determines the state of each place. It writes nothing, so a power cut during the start changes nothing either. An unfinished copy needs no action at the start, because the next write cleans the store or uses its place.

`Store::rescan` does the same and keeps what the store has remembered since the start: failed places, and project slots that it has saved. `Store::save` and `Store::delete` call it, and the firmware calls it before it shows the list again.

`Store::slot` reports each project slot as empty, ready, or damaged, and for the last two also the name. Two flags add what the store can know from the headers:

- Older copy: A confirmed copy that is newer than the current one is damaged.
- Interrupted: The current copy is not confirmed, or an intact unconfirmed copy is newer than the current one. A save or a deletion then ended in one of the steps 5 to 8.

A save that was cut in steps 1 to 4, or whose header does not read as valid, leaves nothing that the store could report. The list then shows the old copy without a remark. Section 7.8 says how the firmware shows the states.

A copy can also read as damaged because an interrupted erase of another place disturbs its cells ([AN500]), so the damage may pass. The store changes nothing by itself. The user can delete a damaged project or try again after a restart. A save of another project overwrites a kept copy only after the user has agreed (Section 7.2).

The rejected alternative was a repair that erases all free places to end such a disturbance. If the header of a copy is disturbed, its place looks free, so the repair could erase the only good version.

The cleaning has the same limit: it cannot tell a disturbed header from an unfinished copy. It reads all places again after each erase, which helps only if the disturbance ends in time. A copy whose confirmation is disturbed also loses its protection while an older confirmed copy exists. This design accepts both, because the vendor note calls the effect very improbable.

A load does not fall back to an older copy when the check of Section 6 refuses the current one. Its CRC is right, so a power cut is not the cause, and the user should see the reason.

### 7.5. Deleting a Project

`Store::delete` prepares a deletion mark, which is written like a save of an empty body: the cleaning and steps 1 and 5 to 8 of Section 7.2, in a place that is chosen in the same way. It returns `None` and writes nothing only if this store has completed a deletion of the slot and no later save or deletion in the slot has begun a step. A slot that merely reads as empty may hold a copy with a weak header, so it gets a mark. The mark is current from then on, and all older copies are free. The firmware asks the user for confirmation, and the crate does not.

- The rules of Sections 7.2 and 7.3 for errors, weak bits, and dropping apply unchanged. After a cut or an error, the project is still there or it is deleted, and a new `Store::delete` starts from the beginning.
- `DamagedCopy` and `replace` work as for a save.
- The messages are "Deleted" after `Done` and `None`, "Not deleted. Delete again." after `Flash`, `Verify`, or a dropped `Delete`, and the question of Section 7.2 after `DamagedCopy`. After `NoGoodPlace`, the message is "The storage has a fault. The project may come back after a restart."
- The mark takes one place, as the project did, until the project slot is saved again.

The alternative was to erase sector 0 of each copy. It was rejected as the normal way because the numbering would then start again at 1. An old copy with weak bits that later reads as valid could then win against a new project in the same slot.

`Delete` erases in two cases, in which it cannot write a mark:

- The highest sequence number of the slot is `0xFFFFFFFF`, so no mark can have a higher one. Only a crafted header leads there.
- At least one place is free, and every free place has failed, for example because the only one is permanently bad. The same `Delete` then goes on with erasing, and the user needs to do nothing.

It erases sector 0 of every place that is not current, damaged, or kept for another project slot, one per call. Places without a valid header come first. The copies follow, with the oldest of each slot first, and the copy of the deleted project with the highest sequence number comes last.

An erase that fails does not end the deletion, because the zeros of Section 7.2 make the place invalid. If the zeros of any place cannot be read back, the deletion still erases the remaining places and then ends with `NoGoodPlace` instead of `Done`. In both cases, the place of the deleted project becomes free, unless it is a bad place itself, so the other projects can be saved again.

Deleting by erasing is weaker than a mark. After an interruption, weak bits can bring back the deleted project or an older version of it, also against a new project in the slot, because the numbering starts again at 1. In the searches of the model with the zeros and one interruption (Section 10.1), this happened only with an exhausted sequence number and not with a bad place. It needs a crafted header and an interruption, so this design accepts it.

### 7.6. Wear

A save of a project erases 1 to 4 sectors of one place. With f free places, a project that is saved again and again uses f + 1 places in turn. With 4 stored projects, that is 2 places, so each is erased at every second save. With one stored project, all 5 take turns. A deletion mark counts as a stored project here, and writing it erases 1 sector.

The data sheets of both flash chips give 100,000 erase cycles [P25Q80H] [UC25HQ80], so the worst case allows about 200,000 saves of one project (calculated). The cleaning adds at most 5 erases per start or error, one in each place. A scheme that also moves projects that do not change would spread the wear further. It was rejected because it writes copies that no user asked for.

### 7.7. Interface to the Flash

The store reaches flash only through this trait. The simulated flash of the tests and `vave-hal` implement it.

```rust
pub trait ProjectFlash {
    fn bytes(&self, place: FlashPlace) -> &[u8; PLACE_BYTES];
    fn erase(&mut self, place: FlashPlace, sector: SectorIndex) -> Result<(), FlashError>;
    fn program(&mut self, place: FlashPlace, page: PageIndex, bytes: &[u8; PAGE_BYTES]) -> Result<(), FlashError>;
}
```

The trait has no addresses. `FlashPlace` runs from 0 to 4, `SectorIndex` from 0 to 3, and `PageIndex` from 0 to 63, so this crate cannot name a byte outside the store.

The hardware layer has these duties:

- It maps the places to the store that Section 9.2 of `docs/design/device-access.md` proposes, `0xC8000..0xDC000`, and to nothing else. Place p, sector s, and page g start at `0xC8000` + p x `0x4000`, plus s x `0x1000` or g x `0x100`.
- Its lowest-level routine still checks each address against the allow-list (SAFE-19).
- `erase` and `program` return only when the chip has finished or a timeout has passed, and their code and data are in RAM (HW-3 and HW-5 in Section 9 of `docs/rust-coding-standards.md`).
- After a write, `bytes` returns what the flash holds, and not stale cache lines. The slice may point into the window through which the chip reads flash. No slice lives during a write, because `erase` and `program` borrow the flash as mutable.

With the figures of Section 4.2 of `docs/research/hardware.md`, 18 ms per sector and 1.70 ms per page, the largest project takes 4 x 18 + 58 x 1.70 = 171 ms to write, and the typical one 18 + 15 x 1.70 = 44 ms (calculated). These times are for erasing and programming alone. The first save after a start takes up to 5 x 18 = 90 ms more for the cleaning (calculated).

Both data sheets give a page of 256 bytes. Their times are typical and maximum values (page 11 of [P25Q80H] and page 53 of [UC25HQ80]):

| Source | Erase of a sector | Program of a page |
| --- | --- | --- |
| Used here | 18 ms | 1.70 ms |
| [P25Q80H] | 8 and 20 ms | 2 and 3 ms, and in a second row 0.6 and 1.5 ms |
| [UC25HQ80] | 7 and 10 ms | 1.5 and 3 ms |

The erase time used here is above both typical values, below the maximum of the P25Q80H, and above that of the UC25HQ80. The page time lies within the range of both chips. With the largest values of the table, 20 and 3 ms, the largest project takes 254 ms without the cleaning (calculated). Question 5 in Section 12 asks whether the data sheets fit the chips of the FM-1.

Encoding, checking, and calculating the CRCs take additional time. For the 56 body pages of the largest project, the encoder produces about 0.4 MB in all, because it starts again for each page (calculated). No figure for its cycles per byte exists, so this document gives no time for it. A test on the unit measures the whole save in M5.

### 7.8. List of Projects

At power-on, the user chooses the project from a list, and no project opens by itself (OD-60). The content of the list is a proposal. The planning of the screens (OD-48) decides its layout.

The list always has 4 entries, in the order of the project slots. Before it appears, the firmware calls `Store::scan`, and `Store::check` for each project slot that has an intact copy. `Store::check` is the first pass of a load, so the list already knows which projects a load would refuse.

| State | The entry shows | Choosing it |
| --- | --- | --- |
| Ready | Number and name | Loads the project |
| Ready, with the flag for an older copy | Number, name, and that this is an older version | Loads the older copy |
| Ready, with the flag for an interruption | Number, name, and that the last save or deletion did not finish | Loads the current copy |
| Refused by the check | Number, name, and the reason, such as "newer firmware" | Shows the reason in full, and offers to delete the project |
| Damaged | Number, name, and "damaged" | Offers to delete the project, or to leave it and try again after a restart |
| Empty | Number and "new", and after an interrupted save also that it did not finish | Opens an empty project |

- An empty project that is opened writes nothing until the user saves it for the first time.
- Until the user has chosen, the open project is empty, and no notes play.
- The project slot of the chosen entry is the target of later saves. The user can also save to another project slot, which makes a copy.
- A refused or damaged project is only deleted or replaced after the user has confirmed it.
- The list does not offer to delete an empty slot.
- The same list opens another project later. If the open project has changes that were not saved, the firmware asks first.

## 8. Versions and Migration

The format version is 1. It rises by one when existing bytes get another meaning or layout, because an older firmware could then misread them. It stays the same for an addition that the checks of an older firmware already refuse as unknown:

| Change | Version | An older firmware refuses a project that uses it with |
| --- | --- | --- |
| Another meaning of an existing code or value, or a new or changed field in an existing record | One higher | `NewerVersion` |
| A new section | The same | `UnknownSection` |
| A new kind of a module or a slot | The same | `UnknownModule` |
| A new parameter number | The same | `UnknownParameter` |
| Another new code of Section 5.5, such as a mode, or an entry at the end of a list | The same | `Range` |
| A neutral value that is no longer the only one | The same | `LaterFeature` |

A project that uses none of the additions still opens in the older firmware.

- The crate reads every version from 1 up to its own and writes only its own. A reader of a changed section gets the version and fills the present types directly. A chain of conversions from version to version would need a buffer for a whole project.
- A load never writes. An old project is written in the new version at the next save, and the copy in the old version stays until a save needs its place.
- A project that an older firmware refuses for one of these reasons stays current in its place and takes part in the numbering, so going back to the newer firmware loses nothing.
- A changed range or curve takes a new parameter number (Section 3 of `docs/design/modulation.md`). The first such change adds a table to the catalogue: kind, old number, new number, and a function that converts the value. The table also applies to the lanes and connections that name the old number. It is not built before it is needed.
- Entries of a list are only added at the end, and none is removed or moved.

Version 1 is fixed with the first build that the owner uses to save projects (proposal). Before that, a change replaces version 1 and its example files, and stored test projects are lost.

If the number or size of the flash places changes, the magic number changes too, and the firmware that makes the change has to move the projects. An older firmware sees such places as free.

## 9. Interface

No function allocates or panics, and the crate forbids unsafe code. These are the main items:

```rust
impl Project {
    pub const fn new() -> Self;
    pub const fn name(&self) -> &ProjectName;
    pub const fn set_name(&mut self, name: ProjectName);
    pub const fn song(&self) -> &Song;
    pub const fn patches(&self) -> &[Patch; TRACKS];
    pub const fn settings(&self) -> &Settings;
    pub const fn shared(&self) -> &[SharedModule; SHARED_PLACES];
    pub const fn sound_mut(&mut self) -> (&mut Song, &mut [Patch; TRACKS]);
    pub const fn settings_mut(&mut self) -> &mut Settings;
    pub const fn shared_mut(&mut self) -> &mut [SharedModule; SHARED_PLACES];
}
impl ProjectName {
    pub const fn new(name: &str) -> Result<Self, NameError>;
    pub fn as_str(&self) -> &str;
}
impl Catalogue {
    pub const fn new(modules: ModuleLists) -> Result<Self, CatalogueError>;
}
impl Store {
    pub fn scan(flash: &impl ProjectFlash) -> Self;
    pub fn rescan(&mut self, flash: &impl ProjectFlash);
    pub fn slot(&self, slot: ProjectSlot) -> SlotState;
    pub fn check(&self, flash: &impl ProjectFlash, slot: ProjectSlot, catalogue: &Catalogue, scratch: &mut Patch) -> Result<(), LoadError>;
    pub fn load(&self, flash: &impl ProjectFlash, slot: ProjectSlot, catalogue: &Catalogue, scratch: &mut Patch, project: &mut Project) -> Result<(), LoadError>;
    pub fn save<'a>(&'a mut self, flash: &impl ProjectFlash, slot: ProjectSlot, replace: Option<ProjectSlot>, catalogue: &Catalogue, project: &'a Project) -> Result<Option<Save<'a>>, SaveError>;
    pub fn delete(&mut self, flash: &impl ProjectFlash, slot: ProjectSlot, replace: Option<ProjectSlot>) -> Option<Delete<'_>>;
}
impl Save<'_> {
    pub fn step(&mut self, flash: &mut impl ProjectFlash, catalogue: &Catalogue, scratch: &mut Patch) -> Result<Progress, SaveError>;
}
impl Delete<'_> {
    pub fn step(&mut self, flash: &mut impl ProjectFlash) -> Result<Progress, SaveError>;
}
```

- `sound_mut` returns both parts, because `Song::change_patch` needs them together.
- `ModuleLists` holds the instruments with the number of tracks that may use each, the inserts, the note effects, the channels, and a list for each shared place.
- `Catalogue::new` refuses a list with two equal kinds, a parameter number of 255, a module that does not fit in its place, and lists whose largest body exceeds 15,872 bytes. A constant evaluates it, so such a catalogue stops the compiler.
- Section 7.2 says when `Store::save` returns `None`, and Section 7.5 when `Store::delete` does.
- `Progress` is `Working` or `Done`. The store updates the states of its places with `Done`, in `rescan`, and during the cleaning. Section 7.2 says which copy is current after a `Save` that failed or was dropped.
- `replace` is `None`, except after a yes to the question of `DamagedCopy`.
- `Delete::step` returns only the errors `Flash`, `Verify`, `DamagedCopy`, and `NoGoodPlace`.

The crate depends on `vave-seq` and `vave-mod` and not on `vave-engine`, because the firmware passes the catalogue. A `Project` belongs in a static, since a function that creates one at run time puts copies on the stack.

| Module | Content |
| --- | --- |
| `counts`, `number` | The sizes of Section 4, `ProjectSlot`, `FlashPlace`, and the other indices |
| `project`, `catalogue` | `Project`, `ProjectName`, `Settings`, `SharedModule`, and the module lists |
| `code` | The codes of Section 5.5, each with its function in both directions |
| `crc`, `header` | The CRC-32 and the header |
| `write`, `read` | The encoder with its page window, and the two passes of the decoder |
| `store`, `flash` | The states of the places, `Save`, `Delete`, and the trait |
| `error` | The errors of Sections 6 and 7 |

The crate needs these changes elsewhere:

- `SLOTS` in `crates/vave-mod/src/counts.rs` stays 4 (OD-55). With more, the types would accept slots that the format does not have, so this crate checks the number at compile time.
- `Source` and `ModulatorKind` in `vave-mod` lose `#[non_exhaustive]`, which the other enums that projects store do not have. Otherwise each `match` on them in this crate needs an arm for unknown variants. A new source without a code, or a new kind with data of its own beside its parameters, would then be noticed only at run time.
- `ModulatorKind` also gets a public list of all kinds, so that the reader finds a kind by the number in its descriptor.
- `just test-host-long` also runs the tests of this crate. It names only `vave-seq` now.

## 10. Host Tests

The tests use a catalogue of their own with small and full modules, and a simulated flash. Random tests use fixed seeds and the kind of generator that the tests of `vave-seq` have, without a new dependency. `just test-host` runs a short form, and `just test-host-long` the full number of cases.

- Round trip: 10,000 random valid projects give an equal project after save and load, apart from the order of notes and the exact value of choices. Saving the loaded project gives the same bytes. The empty and the largest project are named cases, and the largest has the body size that `Catalogue::new` calculates.
- Example files: `tests/project/files/` holds images of a flash place for each version: an empty project, a typical one, and the largest one. A test builds the same project in code and compares. A file of a fixed version is never written again. The current version also has to encode to the same bytes. The files come from the tests and not from a unit.
- Damaged input: for each example file, every possible truncation, every changed bit, and 100,000 random changes of several bytes, each once with the old CRC and once with a corrected one. No case panics. Each gives an error and an unchanged open project, or a valid project that survives another round trip.
- Structure: random sequences of sections and records with correct lengths and random content reach each fault of Section 6 at least once. Each fault also has a named case.
- Limits: a project with one note, page, connection, or drum track too many is refused, and one at the limit is accepted.
- Power cuts: a save and a delete are cut before, during, and after every step. The simulated flash leaves a random part of the bits of an interrupted erase or program unchanged. After a new scan, the project is the old or the new one, all others are unchanged, and the next save succeeds. The test covers 0, 1, and 4 stored projects.
- Weak bits: after one cut, each affected bit reads at random in each scan until its sector is erased. Named cases let the header, the confirmation, or a whole erased sector switch between valid and invalid. Random scans, loads, saves, and deletions of all projects follow. No project is ever lost, a project slot changes only between the old and the new copy, and after the next `Done` in the slot only that copy is found.
- Exhaustive test: a test drives the real `Store`, with small projects, through every reachable state. Section 10.1 specifies it.
- Second cut: the next save is cut too, with bits that keep their value after the cut. The project is one of the versions that a save has written.
- Flash rules: the simulated flash fails the test if a page is programmed twice after an erase, apart from the zeros after a failed erase, or if a save erases a sector of a current copy or, without `replace`, of a kept copy of another slot.
- Failing flash: an error at each step, a bit that does not program, and a body that is damaged after the save leave a project that loads. The last case loads the older copy and reports it. After each error, and after a `Save` or a `Delete` that is dropped between any two steps, the project slot is in a state that Section 7.2 allows for that step, and the next `Store::save` writes a complete copy with a higher sequence number. A `Save` that is dropped before its first step changes nothing.
- Names: 0 and 12 characters and each allowed character survive a save. A name with 13 characters, a character outside `0x20` to `0x7E`, a space at an end, or a byte after its end is refused, also in a header with a correct CRC.
- List: each state of Section 7.8 comes from a named content of the flash. For random content, `check` and `load` give the same result.
- Changes: a documentation test with `compile_fail` shows that an edit during a save does not compile. A second save without a change writes nothing, the first one after a scan always writes, and a new name alone is a change.
- Versions: a header with version 2 and a correct CRC gives `NewerVersion`, and saves of the other projects never use its place.
- Lists: a choice keeps its entry when the list gets longer.

In the emulator, `vave-dsp-check` loads one example file, encodes the project again, and compares the CRC with that of the host. This guards against wrong code from the compiler (Section 9 of `docs/design/architecture.md`).

### 10.1. Exhaustive Test of the Store

On 2026-12-23, a reviewer searched a model of this protocol exhaustively, outside this repository:

| Search | States | Result |
| --- | --- | --- |
| 4 slots, 5 places, one interruption, saves and deletions also dropped between two steps | 8,219,034 | No project is lost, and no deleted project or older version comes back |
| 2 slots, 5 places, one permanently bad place, one interruption, nothing dropped | 1,554,229 | The same, with the zeros after a failed erase. Without them, projects were lost and old versions came back. |
| 2 slots, 3 places, one permanently bad place, no interruption, also dropped | 21,173 | The same |

The model covered the rules of Sections 7.2 to 7.5, except these. Only the exhaustive test of the real store covers them:

- The kept state, `DamagedCopy`, and `replace`. The model had no kept copies and no question to the user.
- The order of the cleaning. The model chose the place before the cleaning and did not read the places again during it.
- A failed erase and its zeros as separate operations, and zeros that fail. The model treated both as one operation, in which the zeros always succeeded.
- A bad place together with 4 slots. The searches with a bad place had 2 slots, and the one with 4 slots had no bad place and no zeros.

No search with disturbed cells (Section 7.4) confirms the present rules.

The exhaustive test is a host test in `just test-host-long`. It runs twice, each time with 4 project slots, 5 places, and one interruption. In the second run, one place is also permanently bad: each erase in it fails from some state on.

- From each state, the test tries a save and a deletion of every slot, and a start. Each operation runs to its end, is dropped after each step, and is interrupted once in each erase and each program, as a power cut and as an error.
- After the interruption, the header, the confirmation, and the body that it hit each read as valid or invalid at every later start, in all combinations.
- In every state, each slot shows the last version that was reported as saved, or the version of a later save that was interrupted. A deleted project does not come back, and a place is free unless a damaged newer copy is kept.
- The test normalizes sequence numbers, so that the number of states is finite. It fails if it reaches a limit on the states before it has visited all.

These sequences are also named tests. A, B, and the numbers stand for projects and flash places:

| Test | Sequence | Expected |
| --- | --- | --- |
| `old_version_stays_away` | Save A at 0, B at 1, A at 2, and A at 3 with a cut in step 7. Start with a valid confirmation, and save B. Start with an invalid confirmation. | B goes to place 4 and not to 2, and A opens as the version of place 2 |
| `deleted_project_stays_away` | The same, with a deletion of A in place of its second save | B goes to place 4, and A is empty |
| `equal_numbers` | Save A. Cut the next save of A in step 7, and start with an invalid confirmation. Cut a further save of A in step 1, and start with that header invalid. Save A or delete it. Start, with every weak bit that is left reading as before the erase. | The cleaning has erased the old header before the new number is chosen, and A is the last saved version or deleted |
| `weak_header_then_delete` | Cut the first save of A in step 5, so that the header reads as invalid. Delete A, and start with the header valid. | `Store::delete` does not return `None`, and A stays empty |
| `exhausted_numbers` | With `0xFFFFFFFF` as the highest number and unconfirmed or weak copies in the free places, delete A. In a second case, each erase in turn reports an error. | A is empty and stays empty at each later start, also after the errors, because of the zeros |
| `bad_only_free_place` | With 4 projects, every erase in the free place fails. Save A, delete B, and save A again. | `NoGoodPlace`, then B is deleted by erasing, then A is saved |
| `bad_place_with_old_copy` | Save A at 0, and let each erase of place 0 fail from then on. Save B, C, and D at 1 to 3, and A at 4. Delete A, and start with any reading of place 0. In a second case, the zeros cannot be read back. | A is deleted and stays empty. In the second case, the deletion ends with `NoGoodPlace` and not with `Done`. |
| `damaged_newer_copy` | With 4 projects, the newest copy of A reads as damaged, and A shows its older version. Save B without and with `replace`. Repeat it with a deletion of B. | First `DamagedCopy` with the slot of A and an unchanged copy, then `Done` |
| `cleaning_is_repeated` | Drop a save after the first erase of its cleaning, and save again | The second save cleans every free place without a valid header |

Two sequences have two interruptions and show the gap of Section 7.3. Their tests record the present result, so that a change of the protocol that closes the gap is noticed:

| Test | Sequence | Result |
| --- | --- | --- |
| `gap_other_save_loses_project` | Save A at 0. Cut the next save of A at 1 in step 7, and start with an invalid confirmation. Cut a further save of A at 1 in step 1, and let the copy read as valid. Save B, which takes place 0. Start with the copy at 1 invalid. | A is lost or damaged |
| `gap_old_version_returns` | In one session, save A at 0 with an error in step 7, at 1 without a fault, and at 2 with an error in step 7. The confirmation at 0 reads as invalid and the one at 2 as valid. Save B, which passes over the failed place 0 and takes place 1. Start with the opposite readings. | A opens as the version of place 0, although the one of place 1 was reported as saved |

## 11. Order of the Work

1. `counts`, `number`, `code`, `crc`, `header`, and `project` with its catalogue.
2. The encoder and the decoder, with the round trips, the damaged input, and the example files.
3. The store with the simulated flash and the power cuts.
4. The implementation of `ProjectFlash` in `vave-hal`, in M5. It makes the allow-list of the firmware non-empty, so the check that no image links flash code changes with it (Section 11.3 of `docs/design/recovery-core.md`).

The first playable version has the list with all 4 projects (proposal). The store supports them from the start, and the choice at power-on (OD-60) needs the list anyway.

## 12. Open Questions

Questions for the owner:

1. Once projects store the identity of their samples, is it right that the unit refuses a project whose sample is missing, and names the sample? This is the proposal. The alternative is to open the project with that track silent. How samples get onto the unit is question 5 in Section 10 of `docs/design/architecture.md`.
2. Is it right that an older firmware refuses a project that a newer one saved? This is the proposal. The alternative is to open it without the unknown parts, which the next save would delete.
3. May stored test projects be lost until version 1 is fixed (Section 8)? This is the proposal.
4. Do the allowed characters of a name (Section 5.2), the messages after a save (Section 7.2), and the content of the list (Section 7.8) suit the owner?

Technical questions:

5. Do the data sheets of the P25Q80H and the UC25HQ80 describe the exact chips of the FM-1? Their identifiers, 85 60 14 (page 50 of [P25Q80H]) and B3 60 14 (page 14 of [UC25HQ80]), match those in Section 4.2 of `docs/research/hardware.md`, where the unit has the second one. That supports the chips but does not prove the variant.
6. Does `bytes` return new data directly after a write, or does the cache have to be cleared first? A test in M5 settles this, before the first build that saves.
7. Do the modules of `vave-engine` stay within the counts of Section 4? `Catalogue::new` answers this at compile time.
8. Do the two flash chips behave as Section 7.3 assumes after an interrupted erase or program? In particular, can an interrupted erase disturb other sectors, as [AN500] says of other chips, how large is the block concerned, and does a second, complete erase end the disturbance? Section 7.4 says what the store does about a disturbed copy, and where its limit is.
9. Below which battery count does the firmware refuse to save (Section 7.3)? The flash gate uses 565 for a flash (Section 8.1 of `docs/design/device-access.md`), which may be stricter than a save needs. A measurement on the unit in M5 can settle it.

## 13. Security Considerations

The attacker supplies the content of the store, for example in a package or a restored backup, or later over USB. A crafted project may not cause a panic, unbounded work, a non-finite value, or an open project that breaks a rule of `Song` or `Patch`. Physical access to the unit, the update path, and the flash routine are out of scope.

- Section 6 lists the checks. They run whether or not the CRC is right, because the CRC detects accidents and not attacks.
- The crate has no unsafe code, no build script, and no dependency outside this repository.
- The interface to the flash cannot name an address, and the allow-list of the hardware layer is a second barrier.
- Crafted headers can hide or replace the projects of the user, and nothing here prevents that. They cannot block saving for good. Each project slot has at most one current or damaged copy, and the user can replace a kept one.

A valid project can still hold extreme sound settings. RT-9 of `docs/rust-coding-standards.md` and the limiter of the master chain cover this residual risk.

## 14. Operational Considerations

The crate has no Cargo features and supports the host and the device.

| Failure | Result | Recovery |
| --- | --- | --- |
| Power cut during a save | The project is the old or the new one (Section 7.3) | Save again. Edits that were only in RAM are lost. |
| Power cut or failure during a deletion | The project is still there, or it is deleted | Delete again |
| Damaged newest copy | The older copy opens, if it still exists, and the screen says so | Save again |
| Two interruptions | In rare cases, a project is lost, or an older version or a deleted project comes back (Section 7.3) | A lost project cannot be recovered. Delete a project that came back. |
| No intact copy | The project slot shows as damaged, and its bytes stay | Try again after a restart, or delete or replace the project |
| Bad flash place | After a failed erase in the cleaning, the save uses another place. If a write fails later, that save fails and the next one uses another place. If no other place is free, every save fails with `NoGoodPlace`. | Save again, or delete another project to make room |
| Refused project | The open project stays, and the screen shows the fault | A firmware that knows the content |
| Failed save | The stored project is the old or the new one (Section 7.2), and the project stays open in RAM | Save again, which uses another free place if there is one |

Projects survive the flashing of a new build only if its package stays below `0xC8000`. The gate allows a package up to `0xDC000` (Section 8.1 of `docs/design/device-access.md`), so a package that reaches into the store would overwrite projects without a warning. A check for this belongs in the gate before the first build that saves (proposal).

Before the first save, the store may hold data of an earlier firmware. Without a valid header, its places count as free.

## 15. References

The repository does not hold these documents.

- [AN500] Renesas Electronics, "NOR Flash Memory Erase Operation", AN500, Rev. A1, 2024-02-13, Section 6.2, pages 15 and 16, <https://www.renesas.com/en/document/apn/nor-flash-memory-erase-operation>.
- [P25Q80H] Puya Semiconductor (Shanghai) Co., Ltd, "P25Q80H Ultra Low Power, 8M-bit Serial Multi I/O Flash Memory Datasheet", V1.7, 2021-01-01, <https://www.puyasemi.com/download_path/%E6%95%B0%E6%8D%AE%E6%89%8B%E5%86%8C/Flash%20%E8%8A%AF%E7%89%87/P25Q80H_Datasheet_V1.7.pdf>.
- [UC25HQ80] UCUN Technology, "UC25HQ80 Ultra Low Power, 8M-bit Serial Flash Memory with Dual, Quad SPI", Version 1.2, 2022-01-04, <http://www.ucuntech.com/uploads/20220324/d8602ea203b2303c2162d067ce715c4c.pdf>.
