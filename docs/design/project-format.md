# Project Format

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-25 |
| Applies to | The portable crate `vave-project`: the stored project, its versions, its validation, and the project store |

## Abstract

A project is stored as a header of fixed layout and a body of tagged sections, each with its length. The body of the largest project takes 14,238 bytes, so 4 projects and one free place fit in 80 KiB. The firmware saves when the user asks for it and, by default, before another project opens. A save writes to a free place, then programs the header, and then confirms it on a page of its own, so a power cut leaves the old project or the new one. A load checks every byte before it changes the open project, and refuses a project as a whole.

## 1. Introduction

The owner decided on a project format that runs on the host (OD-2), 4 projects (OD-58), saving only while playback is stopped (OD-18), on request and by default before another project opens (OD-59), a list of projects at power-on if any is saved (OD-60), and names for projects only (OD-61). The owner also decided what a project holds: 4 tracks (OD-4), 4 clips per track (OD-37), 4 scenes (OD-32, OD-56), notes with three values (OD-16), lanes with a phantom step (OD-15, OD-41), 4 modulators (OD-55), 32 connections, and 4 macros per track (OD-43), 3 inserts and shared sends (OD-6), a mixer and a master chain (OD-9), user tunings (OD-30) that each track selects (OD-45), one random seed, frozen by default (OD-40), and 16 chops for a sampler (OD-91).

Everything else here is a proposal. Section 3 of `docs/design/architecture.md` holds the decisions, and its Section 5 the proposals cited as PROP.

These are out of scope: the instruments and effects themselves (`vave-engine`, specified in `docs/design/engine.md`), the code that erases and programs flash (`vave-hal`), the content of the sample area, and the layout of the screens.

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
| Chops of each track | 4 x `Chops` of `vave-engine` | 16 chops, each with a recording, a start, and an end, or not set |
| Settings | `Settings`, new | Tempo, key and mode of the project, and launch quantization |
| Shared modules | 8 x `SharedModule`, new | The mixer with the send effects, and later the master chain, as modules with up to 12 parameters each |

The chops lie beside the `Patch`, because they are no parameters (Section 4.2.2 of `docs/design/engine.md`). Every track has room for them, although only a sampler plays them, so that the type needs no rule about instruments. Each choice of an instrument for a track empties its chops, as it removes the lanes of the old one. This is so even if the same sampler is chosen again.

`Settings` is needed because `Song` does not hold these values. `Sequencer` takes them as commands, and its status returns the tempo and the launch quantization, but the key and mode only as they apply to a track. After a load, the firmware calls `Sequencer::reset` and then sends the commands of `Settings::commands`, so that no caller can leave one out.

`Patch` describes one track and has no place for a send effect or the master chain. `SharedModule` therefore holds a `ModuleDescriptor` and 12 values. It moves to `vave-engine` if that crate needs the same type.

These are not stored: the lanes in a `Patch`, which come from the playing clip, the seed of a `Patch`, which follows from the seed of the project, the place in the song, playing and waiting clips, and held notes.

### 3.2. What the Engine Supplies

This document does not choose instruments, effects, or parameters. It needs the following from `vave-engine` (`docs/design/engine.md`):

1. One `ModuleDescriptor` for each instrument, insert, set of note effects, and channel, and for each module in a shared place. `vave-seq` already has `MELODIC_EFFECTS`.
2. A kind number that is never used again in the same place, and a parameter number from 0 to 254 that is never used again in the same kind (Section 3 of `docs/design/modulation.md`). Numbers start at 0 and leave gaps only for planned parameters, because each unused number below the highest one costs 2 bytes.
3. The meaning of each of the 8 shared places. Section 8.2 of `docs/design/engine.md` defines it, and in the first version only place 0 is in use.
4. For each instrument, the number of tracks that may use it: 1 for the sampler (OD-49), 2 for the drum kit (OD-52), and 4 for the others. The catalogue (Section 3.4) uses the constant `SAMPLER_TRACKS` of `vave-engine`, and `DRUM_TRACKS` when the drum kit joins it. This crate checks the numbers of the catalogue in each load and save.
5. For each parameter that is added later, a default that leaves the sound of older projects as it was.
6. A way to give CPU1 a whole `Patch` while the audio is silent, because a load replaces the `Patch` of every track.
7. A defined behaviour for an empty place, and for a note that names no hit or chop.
8. Numbers of recordings that never change their meaning, for the chops of a sampler and for the `Sample` parameters of a drum kit. Section 4.2.2 of `docs/design/engine.md` has the rule.
9. A mark on each instrument that plays chops, which `Instrument::with_chops` sets in the catalogue.

A project stores the numbers of its recordings and nothing else about them. A chop names one from 0 to 63, and the `Sample` of a drum hit is `Off`, a number from 1 to 64, `Noise` with the index 65, or one of the drum models from 66 to 80. `Noise` and the models need no recording (Section 7.2 of `docs/design/engine.md`, OD-63, OD-93). The meaning of the other numbers of a hit follows from the model, and their stored form stays the same, because no model turns a value into a choice.

A project whose recording is missing still loads (proposal). This crate does not know the recordings, so it neither checks that one exists nor that it is long enough for a chop. The engine does that when a note plays: a missing recording is silent, and a chop ends at the latest with its recording. No project is thus lost because of a sample, and it plays completely again in a firmware that has the recording. The rejected alternative was to refuse such a project and to name the sample.

### 3.3. Features That Come Later

| Feature | Place in the format |
| --- | --- |
| Seed that is not frozen (OD-40) | A field of the settings. Only the value for a frozen seed is accepted until the sequencer draws new ones (Section 9 of `docs/design/sequencer.md`). |
| Other note effects (OD-25, OD-26, OD-33) | New parameter numbers in the note effects of the track, or a new kind for drums and breaks |
| Adjustable glide curve (OD-47), sidechain source (OD-9, OD-44), time-stretch (OD-11) | New parameter numbers |
| FM, wavetable, and physical modelling (OD-13, OD-57), other inserts and filters (OD-7, OD-8) | New kinds in the catalogue |
| Envelope follower (OD-44) and other modulators | A new `ModulatorKind` with its number |
| More clips or scenes (OD-37) | Their numbers have room in the records. The size has to be calculated again. |
| Wavetables, and other data of an instrument | The reserved section of each track, `0x16` to `0x46` |
| More chops, or more than 64 recordings | Their numbers have room in the record of a chop. The size has to be calculated again. |
| Interface modes, performance effects (OD-34) | A new section |

Tracks, clips, and scenes have no names (OD-61). The screen shows the instrument of a track and the number of a clip or a scene.

### 3.4. The Catalogue

The public static `CATALOGUE` of `vave-project` lists the real modules (proposal). The firmware, the emulator check, and a web page of this project use it, so each of them reads and refuses the same projects. The crate already depends on `vave-engine` and `vave-seq`, which hold the tables, and needs no new dependency for it.

Two alternatives were rejected. A list in `vave-firmware` cannot be used on a computer, so every other program would need a copy, and the copies could differ. A list in `vave-engine` would need the types of `vave-project`, which depends on that crate.

| Place | Modules now | Joins later |
| --- | --- | --- |
| Instrument | Sampler (kind 1, 1 track, with chops), synthesizer (kind 3, 4 tracks) | Drum kit (kind 2, 2 tracks), which `vave-engine` already plays |
| Insert | Filter (kind 1), distortion (kind 2) | The other inserts |
| Note effects | `MELODIC_EFFECTS` (kind 0) | The rhythm effects |
| Channel | `CHANNEL` (kind 0) | |
| Shared place 0 | `MIXER` (kind 0) | |
| Shared places 1 to 7 | None | The master chain |

`Catalogue::lists` returns the lists, so that a screen can offer the modules.

These rules keep the identifiers that projects store stable. They bind from the build that fixes version 1 (Section 8):

1. A module keeps its place and its kind and stays in the catalogue, because a load refuses a project with an unknown module. In one place, a kind never stands for another module.
2. A parameter keeps its number, its curve with the range, its scope, and the value of a note that it adds without a connection. It stays in its module, because a load refuses a value for an unknown parameter. If one of these has to change, a new parameter with a new number joins, and the old one goes on to work as before.
3. A list keeps its entries in their order. New ones join at the end.
4. A parameter that takes a lane or a connection goes on to do so. A load would otherwise refuse the projects that have one.
5. An instrument keeps its chops, and at least as many tracks.
6. A parameter that joins later has a default that leaves the sound of older projects as it was, and that default never changes. The defaults of the parameters that a module had at first may change, because a save always stores their values.

The file `tests/project/files/v1/identifiers.txt` records these rules as facts, one in each line, with the names of the parameters and entries. A test fails if a recorded line is no longer true. A second test fails if a new fact is missing in the file, so an addition only adds lines. It then writes the complete new file to `target/tmp/identifiers.txt`, and its message names the path. The modulators of `vave-mod` are in the file too, because a project stores their numbers in the same way. A new name for the same parameter also changes a line, and the reviewer decides that it is only a name. For rule 6, the file lists for each module the numbers of the parameters that it had at first, such as `0-6, 8-11` for `MIXER`, and it records the default of every other one. A parameter that fills a gap therefore counts as a later one. The first version has none. A third test fails if a later parameter lacks the mark `Descriptor::added_later`, or if one of the first ones has it. Whether a default leaves older projects as they were is up to the reviewer.

A new format version gets a file of its own. Until version 1 is fixed, a change may replace the file.

## 4. Sizes

The largest body follows from the counts in `vave-seq` and `vave-mod`, with 4 slots per track (OD-55), and from the records of Section 5.4. It assumes that every slot holds the step modulator, and that every module stores as many values as its place allows parameters. The second assumption holds while each parameter number is below that count, as in all tables of `docs/design/engine.md`. `Catalogue::new` calculates the size from the actual numbers.

| Part | Arithmetic | Largest | Typical |
| --- | --- | --- | --- |
| Settings | 10 | 10 | 10 |
| Shared modules | 8 x (3 + 12 x 2) | 216 | 27 |
| User tunings | 4 x (1 + 12 x 2) | 100 | 0 |
| Scenes | 4 x 7 | 28 | 28 |
| Modules of the tracks | 4 x ((3 + 128 x 2) + 3 x (3 + 12 x 2) + (3 + 36 x 2) + (3 + 8 x 2)) | 1,736 | 552 |
| Slots | 4 x 4 x (4 + 8 x 2 + 1 + 16 x 2) | 848 | 272 |
| Connections | 4 x 32 x 7 | 896 | 224 |
| Clip records | 16 x 5 | 80 | 40 |
| Notes | 512 x 12 | 6,144 | 1,536 |
| Lane records | 16 x 8 x 15 | 1,920 | 240 |
| Lane values | 64 x 16 x 2 | 2,048 | 256 |
| Chops | 16 x 8 | 128 | 128 |
| Section headers | 21 x 4 | 84 | 80 |
| Body | | 14,238 | 3,393 |
| Flash place, with 512 bytes for the pages of the header and the confirmation | | 14,750 | 3,905 |

`Catalogue::new` calculates the largest body for the modules of a catalogue. That of `CATALOGUE` is 12,637 bytes, without the drum kit. The slots above count the 8 parameters that a slot may have. The step modulator has the largest record of all kinds and only 5 parameters, so with otherwise full places the calculation gives 14,142 bytes. Only one track can have a sampler (OD-49), so the chops count once. With chops on all 4 tracks, the body would take 14,634 bytes and still fit.

The typical project is an assumption, because no project exists yet. Its modules are those of `docs/design/engine.md`:

- A sampler with 6 values and all 16 chops, a drum kit with 127, and 2 synthesizers with 24 each. Each track has a filter with 4 values, a distortion with 3, and a channel with 8. The synthesizer tracks also have the 4 values of `MELODIC_EFFECTS`.
- 2 LFOs, 2 envelopes, and 8 connections per track.
- 8 clips in all, each with 16 notes and 2 lanes of 8 values.
- The mixer with 12 values, and no user tuning.

The drum kit is the largest module of the first version. Its numbers go up to 126 and have 6 gaps, so its record takes 3 + 127 x 2 = 257 bytes for 121 parameters.

A flash place has 4 sectors, which is 16,384 bytes, so its body can take 15,872. The largest body leaves 1,634 bytes. The name is in the header page and takes none of them. A flash place of 3 sectors would be too small, because its body could take only 11,776 bytes.

The store has 5 flash places, for 4 projects (OD-58) and 1 free place. That is 20 sectors, or 80 KiB. A typical project fits in one sector. Section 7.2 of `docs/design/architecture.md` proposes a use for the other 16 KiB of the 96 KiB that were planned before.

If later counts exceed 15,872 bytes, these are the options, in the order in which this document recommends them:

1. Smaller pools or fewer parameters.
2. Flash places of several sizes, chosen per save. This stores more small projects, but whether a save fits then depends on the other projects.
3. A larger store at the cost of samples or code. Five flash places of 5 sectors take 100 KiB. This changes the allow-list in Section 9.2 of `docs/design/device-access.md`, so the owner decides.
4. Fewer projects. Four flash places of 5 sectors take 80 KiB and hold 3 projects.

In RAM, `Project` takes about 14.7 KiB on the device: 10,256 bytes for `Song`, 4 x 944 for the `Patch` and 4 x 192 for the chops of each track, and about 260 for the rest. Saving and loading also need one `Patch` for checks. The buffers on the stack are in Section 9.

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

The CRC-32 uses the reflected polynomial `0xEDB88320`, the start value `0xFFFFFFFF`, and a final inversion. The nine ASCII characters `123456789` give `0xCBF43926`. The crate computes it 4 bits at a time with a table of 64 bytes, without a new dependency.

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
| `0x15`, `0x25`, `0x35`, `0x45` | Chops of a track | No chop is set |
| `0x16`, `0x26`, `0x36`, `0x46` | Reserved for other data of the instrument, such as wavetables | |

The order lets one pass check a track: a slot is known before a connection reads it, a module before a lane moves its parameter, and an instrument before its chops.

A firmware refuses a project that has an unknown or a reserved section, or a newer format version. It does not skip the section, because the next save would then delete the data without telling the user. The copy in flash stays as it is, and a newer firmware can still open it.

### 5.4. Records

Each record starts with its number, and the numbers in a section are strictly ascending. The writer leaves out empty items, and it writes no section without records. Equal projects therefore give equal bytes.

| Section | Record | Bytes |
| --- | --- | --- |
| Settings | One record without a number: tempo in 0.01 BPM (2), key (1), mode (1), launch quantization (1), seed (4), seed mode (1) | 10 |
| Shared modules | Shared place 0 to 7 (1), kind (1), count n (1), n values (2 each) | 3 + 2 n |
| User tunings | Number 0 to 3 (1), 12 offsets in 0.1 cent (2 each) | 25 |
| Scenes | Number 0 to 3 (1), a launch per track (4), key plus 1 or 0 for none (1), mode or 0 without a key (1) | 7 |
| Modules | Place (1), kind (1), count n (1), n values (2 each) | 3 + 2 n |
| Slots | Slot 0 to 3 (1), kind (1), scope (1), count n (1), n values (2 each). The step modulator adds the number of steps, 16 (1), and an amount per step (2 each). | 4 + 2 n, or 37 + 2 n |
| Connections | Number 0 to 31 (1), source (1), scaling source or 0 (1), place of the target (1), parameter number of the target (1), amount (2) | 7 |
| Chops | Number 0 to 15 (1), recording (1), start (3), end (3) | 8 |
| Clips | Clip 0 to 3 (1), steps (1), step length (1), number of notes (1), number of lanes (1), then the notes and the lanes | 5 + notes + lanes |
| Note, in a clip | The 12 bytes of `Note::to_bytes`, in ascending order of step and then pitch byte | 12 |
| Lane, in a clip | Lane 0 to 7 (1), place (1), parameter number (1), interpolation (1), phantom step (1), its own value or 0 (2), a bit per step (8), a value for each set bit in ascending order (2 each) | 15 + 2 per value |

- The start and the end of a chop count samples of its recording. The end is the sample after the last one.
- A clip that is missing has 16 steps of a sixteenth note and is empty, as after `Edit::Clear`.
- A tuning in equal temperament and a scene that changes nothing are empty items.
- In the step bits of a lane, bit s modulo 8 of byte s / 8 stands for step s. Notes and values after the last step of a clip are stored too, because the `Song` keeps them.
- The first byte of a note holds two values. Bits 0 to 5 are the step, and bits 6 and 7 say how the level of the repeats goes on: 0 stays, 1 falls, 2 rises. The last byte is the number of repeats less 1, from 0 to 7, so its bits 3 to 7 are 0. No swing is stored (OD-120).
- The pitch byte holds a note or a scale degree, and the next byte of the note the fine offset, as PROP-13 asks.
- The count n of a module is its highest parameter number plus 1. The value at place i belongs to parameter number i. A number that the module does not have holds `0xFFFF`, which no value uses. So does a parameter that joined the module later (rule 6 in Section 3.4) and has the stored form of its default. An older firmware therefore accepts the module as long as nobody uses the parameter (Section 8).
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
| Chop | The instrument of the track plays chops, by its entry in the catalogue. The number is 0 to 15, the recording below 64, and the end at least 256 samples after the start. |
| Lane | The parameter exists and is not `Fixed`, and no other lane of the clip moves it. `Song` does not check the first two, so this crate does. |
| Pools | All clips together take at most 64 note chunks and 64 lane pages. A clip with n notes takes n / 8 chunks, rounded up. A lane takes a page for each group of 16 steps with a value. |
| Later features | The seed mode has its neutral value, which is frozen |

A parameter that the project does not name takes its default. Every loop is bounded by the length of the body, which is at most 15,872 bytes, or by a count of `vave-seq` or `vave-mod`. No function allocates, recurses, or panics.

`LoadError` holds a fault and its position, which is the section and the offset in the body, so the screen and a test can name them. A fault outside every section has no position, such as a header of a section that is cut off. These are the faults:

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
| `RefusedModule`, `RefusedConnection`, `RefusedLane` | The item breaks a rule of `Patch` or of the lanes. For a module, that is a channel in the catalogue without the 4 macros, which `Catalogue::new` accepts. |
| `RefusedChops` | The track has a section with chops, but no instrument that plays them |
| `PoolFull` | The notes or the lane values do not fit in the pools |
| `StepFull` | More than 8 notes are on a step |
| `LaterFeature` | A field has a value that this firmware does not support yet |
| `Unstable` | The two passes read different bytes |

The checks of a chop are those of `Chop::new` in `vave-engine`, so the format and the sampler have the same limits. No check asks whether a recording exists (Section 3.2).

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

The firmware saves when the user asks for it and, by default, before another project opens. Stopping playback never saves (OD-59), so changes that were not saved are lost when the unit is switched off.

A save runs only while playback is stopped and the output is muted, because a plain erase of a sector keeps interrupts off for 17 to 18 ms (Section 4.2 of `docs/research/hardware.md`). The crate cannot check this.

`Store::save` prepares the save and writes nothing. It first reads the states of all places again. Then it borrows the project and calculates the length of its body.

The first steps run the check of Section 6 on what the encoder produces, before anything is written, and calculate its CRC. `Refused` names the fault and its place, and flash stays as it was.

At the first write after a start or an error, `Save::step` next does the cleaning: it erases sector 0 of each free place without a valid header, one after another, even if the sector reads as blank. After each erase, it reads all places again. If an erase fails, the save goes on. If the cleaning was cut short or had an error, the next write starts it again.

Only then does `Save::step` choose the place and the sequence number. It takes the first free place after the current or damaged one of the project slot, continuing at place 0 after place 4, or the first free place of all if the project slot has neither. It passes over two kinds of places:

- A place that has failed since the start, as long as another free place has not failed.
- A place that holds a copy of any project slot, while another free place that may be chosen holds a copy of the same slot with a lower sequence number. The oldest copy of a slot is thus overwritten first, unless its place has failed.

If no place is free because one is kept, the save ends with a `DamagedCopy`, which stands for the kept copy and names its project slot. The firmware asks the user whether that damaged version may be replaced. After a yes, it calls `Store::save` again with this value as `replace`, and the kept copy then counts as free. The value holds the slot, the sequence number, and the CRC of the body, and only the store creates it. A yes therefore never applies to another version than the one in the question.

Two project slots can have a kept copy at the same time. The error then stands for the first one in the order of the places. If the next save has no room either, its error stands for the other one.

After that, `Save::step` does one step per call:

1. Program the header page of the place with zeros, and in the same call erase sector 0, which holds the old header and its confirmation. Read both pages back.
2. Erase the other sectors that the new copy needs, in ascending order.
3. Program the pages of the body, in ascending order from byte 512.
4. Read the body back from flash. Compare its CRC with that of the first check, and run the check of Section 6 on it again. This takes several calls. If the check refuses the body, compare the CRC once more: with another CRC, the flash has changed, and the save ends with `Verify` and not with `Refused`. Here and in step 8, `NoGoodPlace` takes the place of `Verify` if every free place has now failed.
5. Program the header page.
6. Read the header page back and compare all of it.
7. Program the confirmation page.
8. Read the confirmation page back and compare all of it. Then read the states of all places again. If the new copy is intact and confirmed, the save is `Done`. If it is not, a bit has changed since the earlier steps read it, and the save ends with `Verify`.

If a project slot has an intact confirmed copy, a save that ends before step 7, for whatever reason, leaves that old copy current. A save that ends during step 7 or 8 without `Done` leaves the old or the new copy current, and both are complete. After `Done`, the new copy is current.

A `Save` on which `step` was never called has no effect on flash. The compiler warns when the firmware ignores the result of `Store::save` or `Store::delete`.

The store owns the flash, and `Save` and `Delete` borrow the store as mutable. While one of them exists, nothing else can write, read the list, or scan the flash again. A second store on the same flash could otherwise trust what it remembers while the first one writes, and report a project as saved that is gone. For the same reason, the flash type of the firmware must not implement `Clone`, because a copy of the store needs a copy of the flash. The simulated flash of the tests does implement it.

A step erases at most one sector or programs at most one page, except step 1, which does both. With 1.70 + 18 = 19.7 ms, it is the longest write (calculated from Section 7.7). Between two steps, the firmware can poll USB, feed the watchdog, and draw the progress.

The body is encoded in pieces. The notes of a clip, with the record before them, are a piece, and so are each lane and each other section. The save remembers at which offset the pieces around the last page begin, so it encodes a page without the pieces before it. It needs no buffer for the whole project.

Both checks read the same pieces and go on in the next call after at least 256 bytes. A small project of one page is checked in one call. The rejected alternative was one call for each check. The encoder then ran again from the start for each part of 1,024 bytes, and the call took an estimated 0.37 s for the largest project, during which the screen and the keys stood still.

This works only if the project stays the same during the save. `Save` therefore holds a shared borrow of the `Project`, and the compiler refuses an edit until the save ends. Any difference that steps 4, 6, and 8 find is then a fault of the flash. A change counter or a second CRC would find an edit only after the writes, and the save would have to start again. The price of the borrow is that edits wait until the save ends (Section 7.7), while playback is stopped anyway.

The check in step 4 also ensures that a project that cannot be loaded never replaces one that can. Since the first steps have checked the same bytes, `Refused` in step 4 points to a fault of the crate, because a body that the flash has changed ends the save with `Verify` or `NoGoodPlace`.

The sequence number is 1 more than the highest one of the project slot in the notes of Section 7.5, which hold every header that the store has read or written since the start and not erased, or 1 if there is none. A header counts even when its copy is damaged or unconfirmed, so an old copy that reads correctly again cannot win. At `0xFFFFFFFF`, a save returns `SequenceExhausted`. Only a crafted header gets there, and deleting the project resets the counter, unless an old copy could not be erased. Then its number counts until the next start.

These rules protect the copies against weak bits:

- A sector is always erased before it is programmed, even when it reads as blank.
- Before every erase of sector 0, the store programs the header page of the place with zeros. An erase that is cut or fails can then not leave the old copy valid at some starts and invalid at others. The erase follows even if the zeros report an error, and in the same call of `step`. If a save could be dropped in between, zeros that do not hold would leave a weak header, and a single power cut before that could then lose a project.
- After an erase of sector 0 that reports an error, or that leaves the header page or the confirmation page not blank, the store programs the header page and the confirmation page of that place with zeros, one per call, and reads them back. The place counts as failed even if the zeros succeed. A save that fails in step 1 ends only after the zeros. If both the first zeros and these fail, the old copy may still come back.
- Apart from these zeros, a page is programmed at most once after an erase.
- The old copy is not erased after a save. It stays until another save needs its place, and until then it can replace a new copy that turns out to be damaged.
- Older copies of a project slot are erased before newer ones, except in failed places. Otherwise a newer copy with a weak confirmation could lose to a copy that is older than the one it replaced.
- The cleaning removes headers with weak bits that read as invalid. Such a header has a sequence number that the store cannot see, so a new copy could get the same one.

The zeros go over a header page that already holds data, in every save. The sources do not settle whether that is allowed:

| Source | Statement |
| --- | --- |
| [P25Q80H], page 39 | For the best performance, each page should be programmed only once. For several programs within one page, the data sheet refers to an application note, which this project has not found. It names no limit and forbids nothing. |
| [UC25HQ80], page 28 | The section on the page program says nothing about a second program of a page. |
| [AN500], pages 11 and 12 | An erase first programs the cells that are still erased, so all cells hold zeros before the erase itself. This describes flash of another vendor. |
| [ESP-4061], comments of 2018-01-22, 2018-02-09, and 2018-02-13 | In tests on a P25Q80H, a program that wrote a 1 over an old 0 set the bit back to 1. The author supposes that the bit then lies between 0 and 1, because later reads gave wrong bits. The errors ended when each program also kept the old zeros. The last comment says that the chip erases the page even when a program only changes bits from 1 to 0. |
| [ESP-CORE], `spi_flash_write_puya` | For Puya flash, this code reads the old data, combines it with the new data by a bitwise AND, and programs the result. It thus programs pages that hold data. |
| [AT25DF641A], page 13 | This other chip needs a nibble that is erased before any of its bits is programmed. Otherwise the nibble may hold wrong data. |

A page of zeros never writes a 1 over an old 0, so the fault of [ESP-4061] should not occur here (our inference). The same follows for the program of a confirmation, whose page is blank. If the chip does erase a page for each program, two more things follow, also by inference: a cut during the zeros can leave the page blank or partly erased, which the rules for weak bits cover, and the zeros add wear (Section 7.6). The comments report tests with ESP8266 boards and are no statement of the vendor.

Some chips with error correction also forbid a second program, but neither data sheet of the FM-1 mentions error correction. The store does not depend on the value that the zeros leave, because the erase follows and a header needs a valid CRC. If the zeros do nothing or do not hold, the protection is that of a plain erase. Question 10 in Section 12 stays open.

To limit wear, `Store::save` returns `SaveStart::AlreadySaved` and writes nothing if the flash certainly holds the same project. All of these conditions have to hold:

- The last save or deletion that has written anything ended with `Done`, and its copy is the current one of this project slot. The store remembers only that one place.
- The copy is confirmed and intact when `Store::save` reads it again, and the slot has neither of the two flags of Section 7.4.
- The name and the bytes of the copy equal what the encoder produces now. The store compares them with flash and with no remembered value.

After a start, the first save therefore always writes, because nothing shows that a confirmation from before the start has no weak bits. A save of another project in between also leads to one more write, which costs little and keeps the rule simple.

| `SaveError` | Meaning | State of flash |
| --- | --- | --- |
| `Flash` | The hardware layer reported a failure | As for a save that ends in that step |
| `Verify` | Flash does not hold what was written | As for a save that ends in that step |
| `NoGoodPlace` | As `Flash` or `Verify`, and every free place has now failed | As for a save that ends in that step |
| `DamagedCopy` | No place is free, because a damaged newer copy of another project slot is kept | At most the cleaning has run |
| `Refused` | The check refused the project, with its `LoadError` | Nothing was written, unless step 4 finds the fault. The old copy is current. |
| `TooLarge` | The body is longer than 15,872 bytes | Nothing was written |
| `SequenceExhausted` | The slot has a copy or a note with the number `0xFFFFFFFF` | At most the cleaning has run |

After a failed erase, program, or comparison, the store remembers the place as failed until the next start and chooses another free one if there is one. With 4 projects there is only one free place, so one bad place makes every save end with `NoGoodPlace`. A new save still tries the place again, because the fault may have been temporary. A `Save` that is dropped needs no action, because the next `Store::save` reads the places again.

The project stays open in RAM after every result. Each result has one message for the user, whose wording is a proposal:

| Result | Message |
| --- | --- |
| `Done`, or `SaveStart::AlreadySaved` | Saved |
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
| Before or during step 1 | The old copy is current. The place of the new copy holds an older copy, or nothing valid. |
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
| Header, from the zeros of step 1 | It belonged to a copy that was not current. If that copy reads as valid again, it is older than the current one, or not confirmed. |
| Sector 0, from the erase of step 1 | Its header held zeros, so no old copy can come back. If the zeros had failed, the row above applies. |
| Other sectors, from steps 2 and 3 | No header was programmed after them. |

- After a cut in step 7, one start can find the new copy and the next one the old copy. This ends at the latest when a later save or deletion of the project is `Done`.
- A failed or timed-out erase or program can leave weak bits too, so the same table applies to `Flash` and `Verify`.

After two interruptions, a project can be lost, or an older version or a deleted project can come back. An interruption is a power cut or a failed write. The usual sequence starts with a weak confirmation from step 7, and then the zeros of step 1 over a copy of the same slot are interrupted. An erase that fails or is interrupted after complete zeros does not count here, because no old copy is left in the place. A place that goes bad after one interruption therefore loses nothing, even if a save is dropped right after the failed erase. Three properties make this gap wider than it looks:

- The weak bits have to change in a certain order between starts, but that can happen long after the second interruption.
- A completed save of another project can do the last damage, because it may erase the only sound copy.
- An older version can come back even if the project was saved without a fault between the two interruptions.

If both cuts come at a random moment of a save, the chance that the first hits step 7 and the second hits the zeros of step 1 is 1.70 / 47 x 1.70 / 47 = 0.13% for the typical project. For the largest one, it is 1.70 / 172 x 1.70 / 172 = 0.01% (calculated from Section 7.7). The weak bits then still have to change in the wrong order. A low battery or a failing sector makes such interruptions repeat, so they are not independent.

Accepting this gap is a proposal. Programming the confirmation again at the next start was rejected, because an interruption of that write could weaken a sound confirmation. The firmware reduces the risk instead (proposal): it starts no save and no deletion while the battery count is below a limit. It can read the count (Section 8 of `docs/research/hardware.md`), but no measurement says which count is safe, so the limit is question 9 in Section 12. Without a reading, it saves as usual.

The rejected alternative was to load an unconfirmed copy and also keep the old one. A project slot would then hold two places, and with 4 projects no place would be free to save any of them.

### 7.4. Start and Recovery

`Store::scan` reads the 5 headers, their confirmations, and the CRC of each body with a valid header, and determines the state of each place. It writes nothing, so a power cut during the start changes nothing either. An unfinished copy needs no action at the start, because the next write cleans the store or uses its place.

`Store::rescan` does the same and keeps what the store has remembered since the start: failed places, the headers that it has read or written in each place and that no erase has removed, whether the cleaning has run, and the place that the last write completed. `Store::save` and `Store::delete` call it, and the firmware calls it before it shows the list again.

`Store::slot` reports each project slot as empty, ready, or damaged, and for the last two also the name. Two flags add what the store can know from the headers:

- Older copy: A confirmed copy that is newer than the current one is damaged.
- Interrupted: The current copy is not confirmed, or an intact unconfirmed copy is newer than the current one. A save or a deletion then ended in one of the steps 5 to 8.

Both flags can be set at once, for example when a save was interrupted after an earlier version was damaged. An empty slot can have the flags too, when its deletion mark is the copy in question.

A save that was cut in steps 1 to 4, or whose header does not read as valid, leaves nothing that the store could report. The list then shows the old copy without a remark. Section 7.8 says how the firmware shows the states.

A copy can also read as damaged because an interrupted erase of another place disturbs its cells ([AN500]), so the damage may pass. The store changes nothing by itself. The user can delete a damaged project or try again after a restart. A save of another project overwrites a kept copy only after the user has agreed (Section 7.2).

The rejected alternative was a repair that erases all free places to end such a disturbance. If the header of a copy is disturbed, its place looks free, so the repair could erase the only good version.

The cleaning has the same limit: it cannot tell a disturbed header from an unfinished copy. It reads all places again after each erase, which helps only if the disturbance ends in time. A copy whose confirmation is disturbed also loses its protection while an older confirmed copy exists. This design accepts both, because the vendor note calls the effect very improbable.

A copy whose header cannot be read for a time does not come back over a completed save or deletion of its project slot:

- **Header read or written since the start.** The store keeps the project slot and the sequence number of that header (Section 7.5), so the new copy gets a higher number. The unreadable copy stays in flash, and its place counts as free.
- **Header unreadable since the start.** The store cannot know the number. The cleaning erases the place before the first save or deletion chooses its number.

One case remains. If a header is unreadable since the start, and its place takes neither an erase nor zeros, the older copy can come back over a save that ended with `Done`. The alternative is to refuse every save as long as such a place exists. It was rejected because one bad place would then stop all saves.

The rule costs no erase. It also costs no RAM, because the store already had an entry for each place, for the copies that a failed erase leaves. The rejected alternative was to erase each place whose header becomes unreadable. It costs an erase, and it could destroy the only good version of another project during a passing fault.

The rule protects a project only from saves and deletions of its own slot. A save of another project can still take the place of a copy whose header cannot be read, as the cleaning can. The project then opens in its older version, if there is one.

A load does not fall back to an older copy when the check of Section 6 refuses the current one. Its CRC is right, so a power cut is not the cause, and the user should see the reason.

### 7.5. Deleting a Project

`Store::delete` prepares a deletion mark, which is written like a save of an empty body: the cleaning and steps 1 and 5 to 8 of Section 7.2, in a place that is chosen in the same way. `Store::delete` returns `None` and writes nothing only under the conditions of Section 7.2, with the mark in place of the project. A slot that merely reads as empty may hold a copy with a weak header, so it gets a mark. The mark is current from then on, and all older copies are free. The firmware asks the user for confirmation, and the crate does not.

- The rules of Sections 7.2 and 7.3 for errors, weak bits, and dropping apply unchanged. After a cut or an error, the project is still there or it is deleted, and a new `Store::delete` starts from the beginning.
- `DamagedCopy` and `replace` work as for a save.
- The messages are "Deleted" after `Done` and `None`, "Not deleted. Delete again." after `Flash`, `Verify`, or a dropped `Delete`, and the question of Section 7.2 after `DamagedCopy`. After `NotErased`, the message is "The storage has a fault. The project may still be there, or may come back after a restart." The list then shows whether it is still there.
- The mark takes one place, as the project did, until the project slot is saved again.

The alternative was to erase sector 0 of each copy. It was rejected as the normal way because the numbering would then start again at 1. An old copy with weak bits that later reads as valid could then win against a new project in the same slot.

`Delete` erases in two cases, in which it cannot write a mark:

- The highest sequence number of the slot is `0xFFFFFFFF`, so no mark can have a higher one. Only a crafted header leads there.
- At least one place is free, and every free place has failed, for example because the only one is permanently bad. The same `Delete` then goes on with erasing, and the user needs to do nothing.

It erases sector 0 of every place that is not current, damaged, or kept for another project slot, one per call. Places without a valid header come first. The copies follow, with the oldest of each slot first, and the copy of the deleted project with the highest sequence number comes last.

An erase that fails does not end the deletion, because the zeros of Section 7.2 make the place invalid. If the zeros of a place cannot be read back, the deletion ends with `NotErased` instead of `Done`. What happens to the newest copy of the deleted project then depends on that place:

- If it held an older copy of the same project, the deletion stops before it erases the newest one. Otherwise the older version could take its place, now or at a later start. The project is still there in its newest version, and its place stays in use.
- In all other cases, the deletion erases the newest copy too. The place becomes free, unless it is a bad place itself, so the other projects can be saved again.

The store has a note for each place, with the project slot and the sequence number of the last header that it has read or written there. A copy whose header reads as invalid can still come back, for example after a failed erase. The note stays until an erase of the place succeeds, with both pages read back as blank, or zeros in it can be read back. Every deletion until the next start uses it, also after one that was dropped, so a second attempt stops with `NotErased` before it erases the newest version, too. A failed erase by a save leaves the same note.

If a place that has not failed becomes free, for example after the deletion of another project, the next attempt writes a mark there and ends with `Done`. The mark is newer than the old copy, because its number is above all that the store can read or has a note about. The same is true for a new save in the slot.

After a restart, the store has no notes and goes by the headers that it can read. If the header of an old copy reads as invalid by then, a deletion erases the newest version too. It can end with `NotErased` or, if the zeros of its own reach the place, with `Done`. After `NotErased`, the older version may come back at a later start. A note in flash would need a write of its own, and this design does without it.

A deletion has errors of its own, because `NoGoodPlace` would have another meaning here than for a save:

| `DeleteError` | Meaning |
| --- | --- |
| `Flash`, `Verify`, `DamagedCopy` | As for a save |
| `NotErased` | An old copy could be neither erased nor made invalid. The project is still there if that copy was an older one of it, and otherwise it may come back. |

Deleting by erasing is weaker than a mark. After an interruption, weak bits can bring back the deleted project or an older version of it, also against a new project in the slot, because the numbering starts again at 1 once a restart has removed the notes. It needs a crafted header or a bad place, and an interruption as well, so this design accepts it.

### 7.6. Wear

A save of a project erases 1 to 4 sectors of one place. With f free places, a project that is saved again and again uses f + 1 places in turn. With 4 stored projects, that is 2 places, so each is erased at every second save. With one stored project, all 5 take turns. A deletion mark counts as a stored project here, and writing it erases 1 sector. The zeros add one program of the header page to each erase of sector 0.

If each program of a P25Q80H also erases its page, as [ESP-4061] says, the header page is erased three times in a save: with its sector, for the header, and for the later zeros. The worst case below then falls from 200,000 to about 67,000 saves of one project (calculated, and only if such an erase wears the page as much as a sector erase does).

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

With the figures of Section 4.2 of `docs/research/hardware.md`, 18 ms per sector and 1.70 ms per page, the largest project takes 4 x 18 + 59 x 1.70 = 172 ms to write, and the typical one 18 + 17 x 1.70 = 47 ms (calculated). These times are for erasing and programming alone, with the zeros of step 1. A call of `step` that erases sector 0 also programs the zeros and takes 19.7 ms (calculated). The first save after a start takes up to 5 x (18 + 1.70) = 99 ms more for the cleaning (calculated).

Both data sheets give a page of 256 bytes. Their times are typical and maximum values (page 11 of [P25Q80H] and page 53 of [UC25HQ80]):

| Source | Erase of a sector | Program of a page |
| --- | --- | --- |
| Used here | 18 ms | 1.70 ms |
| [P25Q80H] | 8 and 20 ms | 2 and 3 ms, and in a second row 0.6 and 1.5 ms |
| [UC25HQ80] | 7 and 10 ms | 1.5 and 3 ms |

The erase time used here is above both typical values, below the maximum of the P25Q80H, and above that of the UC25HQ80. The page time lies within the range of both chips. With the largest values of the table, 20 and 3 ms, the largest project takes 257 ms without the cleaning, and the longest call 23 ms (calculated). Question 5 in Section 12 asks whether the data sheets fit the chips of the FM-1.

Encoding, checking, and calculating the CRCs take additional time, an estimated 0.10 s for the largest project (Section 9). The encoder and both checks go on from step to step (Section 7.2), so the longest call computes for an estimated 4.6 ms (Section 9). Reading the states of all places takes 3.8 ms when each place holds the largest project. A test on the unit measures the whole save and its longest step in M5.

### 7.8. List of Projects

At power-on, the user chooses the project from a list, and no saved project opens by itself. If no project is saved, the list does not appear, and an empty project opens (OD-60). It takes the first project slot, and a slot with a damaged or refused project counts as saved, so that the list shows it (proposal). The content of the list is a proposal. The planning of the screens (OD-48) decides its layout.

The list always has 4 entries, in the order of the project slots. Before it appears, the firmware calls `Store::scan`, and `Store::check` for each project slot that has an intact copy. `Store::check` is the first pass of a load, so the list already knows which projects a load would refuse.

| State | The entry shows | Choosing it |
| --- | --- | --- |
| Ready | Number and name | Loads the project |
| Ready, with the flag for an older copy | Number, name, and that this is an older version | Loads the older copy |
| Ready, with the flag for an interruption | Number, name, and that the last save or deletion did not finish | Loads the current copy |
| Ready, with both flags | Number, name, and both remarks | Loads the older copy |
| Refused by the check | Number, name, and the reason, such as "newer firmware" | Shows the reason in full, and offers to delete the project |
| Damaged | Number, name, and "damaged" | Offers to delete the project, or to leave it and try again after a restart |
| Empty | Number and "new", and after an interrupted save also that it did not finish | Opens an empty project |

- An empty project that is opened writes nothing until its first save, which the user asks for or which comes before another project opens.
- If the list appears at power-on, the open project is empty and no notes play until the user has chosen.
- The project slot of the chosen entry is the target of later saves. The user can also save to another project slot, which makes a copy.
- A refused or damaged project is only deleted or replaced after the user has confirmed it.
- The list does not offer to delete an empty slot.
- The same list opens another project later. If the open project has changes that were not saved, the firmware saves them before it opens the other one, or asks first if a setting of the unit says so (OD-59).

### 7.9. Switching Projects During Playback

The owner decided to reserve the memory for a second project now and to build this feature later (OD-118). The design in this section is a proposal (question 11 in Section 12). Until then, a load comes only while playback is stopped.

The firmware holds a second `Project` in RAM. It loads the next project there beside playback, and switches at a launch time, such as the next bar.

| Memory | Bytes |
| --- | --- |
| Room for the open project, 48 KiB | 49,152 |
| Song, patches, and state of `vave-seq`, with 4,156 bytes for the history of the undo | 32,988 |
| Name, settings, chops, and shared modules of the open project | 1,028 |
| Scratch `Patch` of a check | 944 |
| Second `Project` | 15,060 |
| Missing, without the state of the screen | 868 |

The sizes are calculated for the device. The second `Project` therefore needs a room of its own, for which Section 7.1 of `docs/design/architecture.md` proposes a row of 15 KiB. The open project then has 14,192 bytes left for the state of the screen. The history belongs to the open project and is emptied by a switch, so it needs no second one.

1. **Load in steps.** One call of `Store::load` takes an estimated 5 ms of a whole core for the usual project and 19 ms for the largest one (Section 9), and a block lasts 2.9 ms. The main loop therefore reads a few records at a time in the time that the engine leaves. The reader can go on in another call, as the check of a save does, but `Store::load` has no such form yet. The second `Project` is not playing, so one pass that empties it after a fault can replace the check and the transfer.
2. **Switch.** At the launch time, the sequencer takes the song and the settings of the second project, and the engine takes its patches. It takes at most one patch per block, so the 4 tracks need 4 blocks, or 11.6 ms. All voices of the old project end, while the tails of the delay and the reverb go on. The first notes of a track can be late by up to 4 blocks, and by one more fade length if its instrument is of another kind (Section 9 of `docs/design/engine.md`).
3. **Save the old project later.** Flash is written only while playback is stopped (OD-18). If the old project has changes, it stays in the second place until playback stops, and the user can save it then. Until it is saved or dropped, no third project can be loaded.

The alternative without a second project is to stop, load, and start again. The pause then lasts at least as long as the load.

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

A project that uses none of the additions still opens in the older firmware, also after a newer one has saved it. For a new parameter number, this follows from the mark `Descriptor::added_later`. Without the mark, a save would store the default, and the older firmware would refuse the number. A lane or a connection of the parameter uses it, whatever its value is.

- The crate reads every version from 1 up to its own and writes only its own. A reader of a changed section gets the version and fills the present types directly. A chain of conversions from version to version would need a buffer for a whole project.
- A load never writes. An old project is written in the new version at the next save, and the copy in the old version stays until a save needs its place.
- A project that an older firmware refuses for one of these reasons stays current in its place and takes part in the numbering, so going back to the newer firmware loses nothing.
- A changed range or curve takes a new parameter number (Section 3.4). The first such change adds a table to the catalogue: kind, old number, new number, and a function that converts the value. The table also applies to the lanes and connections that name the old number. It is not built before it is needed.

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
    pub const fn chops(&self) -> &[Chops; TRACKS];
    pub const fn settings(&self) -> &Settings;
    pub const fn shared(&self) -> &[SharedModule; SHARED_PLACES];
    pub fn edit_song(&mut self, edit: &Edit) -> Result<(), EditError>;
    pub fn edit_song_in(&mut self, history: &mut History, edit: &Edit) -> Result<(), HistoryError>;
    pub fn undo(&mut self, history: &mut History, exchange: impl FnMut(Other) -> [u8; OTHER_BYTES]) -> Option<Changed>;
    pub fn redo(&mut self, history: &mut History, exchange: impl FnMut(Other) -> [u8; OTHER_BYTES]) -> Option<Changed>;
    pub fn change_patch(&mut self, track: TrackIndex, change: &PatchChange) -> Result<(), PatchError>;
    pub const fn chops_mut(&mut self, track: TrackIndex) -> &mut Chops;
    pub const fn settings_mut(&mut self) -> &mut Settings;
    pub const fn shared_mut(&mut self) -> &mut [SharedModule; SHARED_PLACES];
}
impl Settings {
    pub const fn commands(self) -> [Command; 3];
}
impl ProjectName {
    pub const fn new(name: &str) -> Result<Self, NameError>;
    pub fn as_str(&self) -> &str;
}
impl Catalogue {
    pub const fn new(modules: ModuleLists) -> Result<Self, CatalogueError>;
    pub const fn lists(&self) -> &ModuleLists;
}
impl Instrument {
    pub const fn new(module: &'static ModuleDescriptor, tracks: usize) -> Self;
    pub const fn with_chops(self) -> Self;
}
pub static CATALOGUE: Catalogue;
impl<'a> StoredCopy<'a> {
    pub fn read(place: &'a [u8; PLACE_BYTES]) -> Option<Self>;
    pub fn check(&self, catalogue: &Catalogue, scratch: &mut Patch) -> Result<(), LoadError>;
    pub fn load(&self, catalogue: &Catalogue, scratch: &mut Patch, project: &mut Project) -> Result<(), LoadError>;
}
pub fn write_copy(project: &Project, slot: ProjectSlot, sequence: NonZeroU32, place: &mut [u8; PLACE_BYTES]) -> bool;
impl<F: ProjectFlash> Store<F> {
    pub fn scan(flash: F) -> Self;
    pub fn rescan(&mut self);
    pub const fn flash(&self) -> &F;
    pub fn into_flash(self) -> F;
    pub fn slot(&self, slot: ProjectSlot) -> SlotState;
    pub fn check(&self, slot: ProjectSlot, catalogue: &Catalogue, scratch: &mut Patch) -> Result<(), LoadError>;
    pub fn load(&self, slot: ProjectSlot, catalogue: &Catalogue, scratch: &mut Patch, project: &mut Project) -> Result<(), LoadError>;
    pub fn save<'a>(&'a mut self, slot: ProjectSlot, replace: Option<DamagedCopy>, project: &'a Project, catalogue: &'a Catalogue, scratch: &'a mut Patch) -> Result<SaveStart<'a, F>, SaveError>;
    pub fn delete(&mut self, slot: ProjectSlot, replace: Option<DamagedCopy>) -> Option<Delete<'_, F>>;
}
pub enum SaveStart<'a, F> {
    AlreadySaved,
    Writing(Save<'a, F>),
}
impl<F: ProjectFlash> Save<'_, F> {
    pub fn step(&mut self) -> Result<Progress, SaveError>;
}
impl<F: ProjectFlash> Delete<'_, F> {
    pub fn step(&mut self) -> Result<Progress, DeleteError>;
}
impl DamagedCopy {
    pub const fn slot(self) -> ProjectSlot;
}
```

- `StoredCopy` and `write_copy` turn a flash place in RAM into a project and back, without the store. The host tests and the emulator check use them, and the store reads each place through `StoredCopy`. The result `true` of `write_copy` says only that the body fits. A `Project` can hold things that no load takes, such as a module outside the catalogue, so only `StoredCopy::check` shows whether a copy loads.
- `change_patch` removes the lanes of a module that goes away, as `Song::change_patch` does. The firmware cannot reach a patch of a project in another way, so no change of the sound leaves a lane without its parameter.
- `edit_song_in`, `undo`, and `redo` keep the history of Section 6.3 of `docs/design/sequencer.md`, which the firmware holds beside the project. `edit_song` goes past it and so empties it, as a load does.
- `edit_song` and `edit_song_in` refuse a lane for a parameter that no module of the track has, with `EditError::NoParameter`. A `Song` does not know the patches and accepts it. No save could store such a lane, and an undo could bring it back after a new module has taken the parameter.
- `chops_mut` works for every track, because a `Project` does not know which instruments play chops. The check at the beginning of a save ends with `Refused` if a track without such an instrument has a chop. The firmware therefore offers chops only on a track with a sampler.
- `ModuleLists` holds the instruments with the number of tracks that may use each and whether it plays chops, the inserts, the note effects, the channels, and a list for each shared place.
- `Catalogue::new` refuses a list with two equal kinds, a parameter number of 255, a module that does not fit in its place, and lists whose largest body exceeds 15,872 bytes. A constant evaluates it, so such a catalogue stops the compiler.
- Section 7.2 says when `Store::save` returns `AlreadySaved`, and Section 7.5 when `Store::delete` returns `None`.
- `Progress` is `Working` or `Done`. The store updates the states of its places with `Done`, in `rescan`, and during the cleaning. Section 7.2 says which copy is current after a `Save` that failed or was dropped.
- `replace` is `None`, except after a yes to the question of `DamagedCopy`. It then is the value of that error.
- A `Save` holds the catalogue and the scratch `Patch` until it ends, because its check goes on from step to step. The rejected alternative was to pass both to each step, where a caller could pass another `Patch` or a changed one.
- `into_flash` gives up what the store has remembered since the start. Only a new `scan` can use the flash again.
- After a `Save` or a `Delete` has ended, `step` returns the same result again and writes nothing.

The crate depends on `vave-seq`, on `vave-mod`, and on `vave-engine` for the tables of the catalogue and the types `Chop` and `Chops`. The rejected alternative to the last two was a chop type of its own, whose limits could differ from those of the sampler. Every function takes the catalogue as an argument, so the tests can use small and full modules. A `Project` belongs in a static, since a function that creates one at run time puts copies on the stack.

Saving and loading run on the main stack, which Section 7.1 of `docs/design/architecture.md` sizes and Section 11.1 of `docs/design/engine.md` divides. The crate uses these buffers on it:

| Buffer | Bytes |
| --- | --- |
| The encoder: the notes of a clip, up to 128 | 1,536 |
| The decoder: the window through which it reads the body | 512 |
| A step that programs a page: the page | 256 |

The check before a save runs the encoder inside the decoder, so both of their buffers are on the stack at once, 2,048 bytes. In step 4, the decoder reads from flash and needs only its own. The encoder sorts the notes with a heap. The sort of `core` calls itself, so its need for stack would depend on the notes.

The kernels `store-usual` and `store-largest` save, check, and load a project of `CATALOGUE` with a `Store` whose flash is in RAM. `just device-cost` ran them in the emulator on 2026-12-25, with the firmware profile. It gave these figures, of which the cycles are the calibrated estimate (Section 5.5 of `docs/design/benchmark.md`):

| Function | Stack in bytes | Usual project, in cycles | Largest project, in cycles |
| --- | --- | --- | --- |
| `Store::scan` | 856 | 337,986 | 1,206,507 |
| `Store::save`, before a write | 2,496 | 547,384 | 1,906,203 |
| `Store::save`, which returns `AlreadySaved` | 2,496 | 1,769,199 | 6,921,407 |
| `Save::step`, the longest call | 3,804 | 445,108 | 1,470,772 |
| `Save::step`, all calls | 3,804 | 7,237,284 | 29,049,886 |
| `Store::check` | 1,492 | 709,429 | 2,386,841 |
| `Store::load`, with its check | 2,184 | 1,659,965 | 6,167,253 |
| `Store::delete` | 2,000 | | |
| `Delete::step` | 2,372 | | |

- The largest project has the size that `Catalogue::new` calculates (Section 4). The usual one is the typical project of Section 4 with a synthesizer in place of the drum kit, and its body takes 3,198 bytes. With the kit, one record grows by 206 bytes. The other 4 places hold copies of the same size, so every reading of the states takes as long as it can.
- At 320 MHz, a load takes 5.2 ms for the usual project and 19.3 ms for the largest one (calculated). A whole save takes 24 and 97 ms, and its longest step 1.4 and 4.6 ms, without the time of the flash.
- No step reads the states of all places more than once, also after a write that failed. With the usual project, the longest step of a save with faults takes 1.4 ms, and that of a deletion 1.7 ms (estimated from `store-faults`). When each place holds the largest project, one reading takes 3.8 ms.
- The longest call for the largest project is the `Store::save` that returns `AlreadySaved`, with 21.6 ms. It writes nothing and compares the whole project with flash.
- The cycles leave out the misses of the caches, for code and for the bytes in flash, so the unit is slower.
- The stack counts from the caller down, with everything that the function calls, and is the largest value of three kernels. The third one, `store-faults`, runs saves, deletions, checks, and loads while erases or programs fail, a page gets a wrong bit, copies are damaged, or the flash changes during a load. None of these paths goes deeper than the others, except that a failed deletion needs the 2,372 bytes of the table.
- The stack stays within the 6,308 bytes that Section 11.1 of `docs/design/engine.md` leaves for the screen, the controls, and saving. No function of this crate has a frame above 2 KiB. The largest ones are the encoder with 1,644 bytes and the decoder with 868, without the registers that they save (measured in the linked image).

Once the firmware saves projects, `just check-device-stack-depth` also covers the paths that the kernels do not reach (Section 5 of `docs/design/device-toolchain.md`). That check stops at calls through a pointer until they are listed, and the encoder and the decoder have such calls.

| Module | Content |
| --- | --- |
| `counts`, `number` | The sizes of Section 4, `ProjectSlot`, `FlashPlace`, and the other indices |
| `project`, `catalogue`, `modules` | `Project`, `ProjectName`, `Settings`, `SharedModule`, the module lists, and `CATALOGUE` |
| `code`, `value` | The codes of Section 5.5 and the parameter values of Section 5.6, each in both directions |
| `crc`, `header` | The CRC-32 and the header |
| `write`, `read` | The encoder, which can write any part of the body, and the decoder, which can go on in another call |
| `image` | `StoredCopy` and `write_copy` |
| `store`, `writer` | The states of the places, and the steps of `Save` and `Delete` |
| `flash` | The trait `ProjectFlash` |
| `error` | The errors of Sections 6 and 7 |

`Source` and `ModulatorKind` in `vave-mod` are exhaustive, like the other enums that projects store. A new source without a code, or a new kind with data of its own beside its parameters, therefore stops the compiler. `ModulatorKind::ALL` lets the reader find a kind by the number in its descriptor.

`SLOTS` in `crates/vave-mod/src/counts.rs` stays 4 (OD-55). With more, the types would accept slots that the format does not have, so this crate checks the number at compile time.

## 10. Host Tests

Most tests use a catalogue of their own with small and full modules, and a simulated flash. Random tests use fixed seeds and the kind of generator that the tests of `vave-seq` have, without a new dependency. `just test-host` runs a short form, and `just test-host-long` the full number of cases.

- Round trip: 10,000 random valid projects give an equal project after save and load, apart from the order of notes and the exact value of choices. Saving the loaded project gives the same bytes. The empty and the largest project are named cases, and the largest has the body size that `Catalogue::new` calculates.
- Example files: `tests/project/files/` holds images of a flash place for each version: an empty project, a typical one, one with the codes of the lists, places, notes, and lanes, and the largest one. A test builds the same project in code and compares. A file of a fixed version is never written again. The current version also has to encode to the same bytes. The files come from the tests and not from a unit.
- Identifiers: the two tests of Section 3.4 compare `CATALOGUE` with the recorded file. Further tests change each kind of identifier in a small module and show that a recorded line breaks, and that an addition breaks none.
- Playback: a project with the modules of `CATALOGUE` plays from its first scene, once as it is and once after a save and a load. Every sample after the inserts and every value of the tracks and the mixer has the same bits. The cases are each parameter of the sampler track and of a synthesizer track at each of its ends, all parameters at one end, and random values. The project has all inserts, modulators, connections, lanes, chops, and chords whose notes were not added in the order of a save.
- Codes: each code of Section 5.5 and each byte of a note is compared with a literal number, because the writer and the reader share their tables, and a round trip does not notice two codes that change places. The names in the lists of `MELODIC_EFFECTS` and of the modulators are pinned in their order as well.
- Truncated input: each possible length of the body of each example file. A body loads if it ends with a section, and any other one gives `Truncated`, or `MissingSection` if it is empty.
- Damaged input: for each example file, every changed bit, and 100,000 random changes of several bytes, each once with the old CRC and once with a corrected one. No case panics. Each load goes over an open project. It gives an error and leaves that project unchanged, or it gives a valid project that equals the one of a load into an empty project and survives another round trip.
- Structure: random sequences of sections and records with correct lengths and random content reach each fault of Section 6 at least once. Each fault also has a named case.
- Limits: a project with one note, page, connection, or drum track too many is refused, and one at the limit is accepted.
- Power cuts: a save and a delete are cut before, during, and after every step. The simulated flash leaves a random part of the bits of an interrupted erase or program unchanged. After a new scan, the project is the old or the new one, all others are unchanged, and the next save succeeds. The test covers 0, 1, and 4 stored projects.
- Weak bits: after one cut, each affected bit reads at random in each scan until its sector is erased. Named cases let the header, the confirmation, or a whole erased sector switch between valid and invalid. Random scans, loads, saves, and deletions of all projects follow. No project is ever lost, a project slot changes only between the old and the new copy, and after the next `Done` in the slot only that copy is found.
- Exhaustive test: searches drive the real `Store`, with small projects, through every state that their limits allow. Section 10.1 specifies them.
- Second cut: the next save is cut too, with bits that keep their value after the cut. The project is one of the versions that a save has written.
- Changed bits: after each step from the last page of the body on, one bit of the new copy changes, and the save goes on. It ends with `Verify`, with `NoGoodPlace` if no other place is free, or with `Done` and a copy that loads after a start.
- Flash rules: the simulated flash fails the test if a page is programmed twice after an erase, apart from the zeros of Section 7.2, if sector 0 is erased without zeros in its header page just before, or if a save erases a sector of a current copy or, without `replace`, of a kept copy of another slot.
- Failing flash: an error at each step, a bit that does not program, and a body that is damaged after the save leave a project that loads. The last case loads the older copy and reports it. After each error, and after a `Save` or a `Delete` that is dropped between any two steps, the project slot is in a state that Section 7.2 allows for that step, and the next `Store::save` writes a complete copy with a higher sequence number. A `Save` that is dropped before its first step changes nothing.
- Names: 0 and 12 characters and each allowed character survive a save. A name with 13 characters, a character outside `0x20` to `0x7E`, a space at an end, or a byte after its end is refused, also in a header with a correct CRC.
- List: each state of Section 7.8 comes from a named content of the flash. For random content, `check` and `load` give the same result.
- Work of the encoder: a part of the body is encoded from the piece in which the last part starts, or from its own when the parts do not overlap, and never from an earlier one.
- Ended writes: after each kind of end, more calls of `step` return the same result and leave the flash as it is.
- Changes: documentation tests with `compile_fail` show that an edit and a look at the store during a save do not compile. A second save without a change writes nothing, also when a write of another project has ended without room or without a number in between. The first save after a scan always writes, and a new name alone is a change.
- Versions: a header with version 2 and a correct CRC gives `NewerVersion`, and saves of the other projects never use its place.
- Lists: a choice keeps its entry when the list gets longer.

In the emulator, the kernel `project` of `vave-kernels` builds a project, encodes it, loads the bytes, and encodes the project again. It also checks copies with a wrong bit, and copies with a wrong byte and corrected checksums, so that the checks of the records run too. The kernels `store-usual`, `store-largest`, and `store-faults` use the store (Section 9). The results have to match those of the host. This guards against wrong code from the compiler (Section 9 of `docs/design/architecture.md`).

### 10.1. Exhaustive Test of the Store

On 2026-12-23, a reviewer searched a model of this protocol exhaustively, outside this repository:

| Search | States | Result |
| --- | --- | --- |
| 4 slots, 5 places, one interruption, saves and deletions also dropped between two steps | 8,219,034 | No project is lost, and no deleted project or older version comes back |
| 2 slots, 5 places, one permanently bad place, one interruption, nothing dropped | 1,554,229 | The same, with the zeros after a failed erase. Without them, projects were lost and old versions came back. |
| 2 slots, 3 places, one permanently bad place, no interruption, also dropped | 21,173 | The same |

The model had no kept copies, chose the place before the cleaning, and treated a failed erase and its zeros as one operation that always succeeded. No search with disturbed cells (Section 7.4) confirms the present rules.

The exhaustive test drives the real `Store` through a simulated flash. From each state, it tries a start, and a save and a deletion of every project slot. Each of them runs to its end and is dropped after each write, except after a page of the body, where a drop leaves the same as a drop before it. A search with n project slots has n + 1 places. Other projects, which never change, fill the rest of the 5 places. Each search adds one of these faults:

- An interruption: one erase or program is cut or reports an error, once in a sequence. After it, the header, the confirmation, and the body that it hit each read as valid or invalid at every later start, in all combinations.
- A bad place: from some state on, each erase in one place fails, and leaves the copy there as an interruption does.
- Damage: the header, the confirmation, or the body of one sound copy becomes unreliable in the same way, once in a sequence and without an interruption. This is the way to a kept copy.

These properties hold in every state:

- Each project slot shows the last version that was reported as saved, or a later one whose save did not end. It shows no project only if it held none, or if a deletion has begun.
- A save or a deletion fails only in a run with a fault, and `DamagedCopy` appears only with damage, or with a bad place and an interruption together.
- With damage, the damaged project slot may show anything until its next save or deletion that ends with `Done`, and from then on the first property holds for it too.
- With damage, no other project than the damaged one changes. The newest confirmed copy of the damaged one, if its body is damaged, stays as it is until a save or a deletion of the same slot, or one with `replace`.
- A save or a deletion after `Done` that repeats the last one writes nothing, unless the deletion had to erase.

The test normalizes the sequence numbers and the order of the project slots, so that the number of states is finite. The notes of the store follow the copies. With 1 or 2 project slots, the numbers keep their order and their distances up to 3. With 3 or 4, those up to the highest number in a header without weak bits keep only their order. This is an approximation, because an interrupted erase can weaken that header later, and the distance to the next lower number then decides which copy is newer. The test fails if it reaches a limit on the states before it has visited all.

| Search | States | Recipe |
| --- | --- | --- |
| 1 project slot, with each fault, and 2 without a fault | 4,000 to 29,000 each | `just test-host` |
| 2 project slots, with each fault, and with a bad place and an interruption together | 123,015 to 1,797,778 each | `just test-host-long` |
| 3 and 4 project slots, the same | The next table | `just test-host-store-search` |

The searches with 4 project slots begin with a stored project in each, so one place is free. The others begin with empty slots.

The searches of the first two rows run in CI, so they cover the present `Save` and `Delete`. The large ones do not run in CI, and they have to run again after each change to the order of the writes or to what the store remembers. They ran on 2026-12-25 with the present store. These are the results:

| Project slots | Fault | States | Result |
| --- | --- | --- | --- |
| 3 | An interruption | 1,679,699 | All visited, every property holds |
| 3 | Damage | 3,221,602 | The same |
| 3 | A bad place | 550,991 | The same |
| 3 | A bad place and an interruption together | 9,304,835 | The same |
| 4 | An interruption | 2,350,835 | The same |
| 4 | Damage | 1,323,330 | The same |
| 4 | A bad place | 186,925 | The same |
| 4 | A bad place and an interruption together | 8,086,337 | All that sequences of up to 8 operations reach, every property holds |

An operation is a save, a deletion, a start, or a fault that hits between them. The last search did not reach its end, so longer sequences with 4 project slots are not covered. The test stops at the same limit. Every search allows at most one bad place, so only the named tests below cover two. The damage in a search hits only headers that the store has read, so a header that it has written and not read yet is covered by a named test, too.

These sequences are also named tests. A, B, and the numbers stand for projects and flash places:

| Test | Sequence | Expected |
| --- | --- | --- |
| `old_version_stays_away` | Save A at 0, B at 1, A at 2, and A at 3 with a cut in step 7. Start with a valid confirmation, and save B. Start with an invalid confirmation. | B goes to place 4 and not to 2, and A opens as the version of place 2 |
| `deleted_project_stays_away` | The same, with a deletion of A in place of its second save | B goes to place 4, and A is empty |
| `a_new_copy_never_shares_its_number_with_a_weak_one` | Save A. Cut the next save of A in step 7, and start with an invalid confirmation. Cut a further save of A in the zeros of step 1, and start with that header invalid. Save A or delete it. Start, with every weak bit that is left reading as before the zeros. | The cleaning has erased the old header before the new number is chosen, and A is the last saved version or deleted |
| `an_unreadable_header_does_not_come_back_after_a_save` | In one session, save A at 0 and 1, and C at 0 and 2. The header at 1 cannot be read. Save A, which goes to place 0, or delete it. Start with the header at 1 valid. In a second case, a start comes before the last write. | A opens as the version that was saved last, or is empty |
| `a_dropped_copy_in_a_dead_place_does_not_share_its_number` | Save A at 0. Drop the next save of A at 1 after step 7. Then the header at 1 cannot be read, and every erase and program there fails. Save A twice, and start with the header at 1 valid. | `Flash`, then `Done`, and A opens as the version that was saved last |
| `a_deletion_covers_a_copy_with_a_weak_header` | Cut the first save of A in step 5, so that the header reads as invalid. Delete A, and start with the header valid. | `Store::delete` does not return `None`, and A stays empty |
| `a_deletion_works_when_the_numbers_are_exhausted` | With `0xFFFFFFFF` as the highest number and unconfirmed or weak copies in the free places, delete A. In a second case, each erase or program in turn reports an error. | A is empty and stays empty at each later start, also after the errors, because of the zeros |
| `a_deletion_makes_room_when_the_only_free_place_is_bad` | With 4 projects, every erase in the free place fails. Save A, delete B, and save A again. | `NoGoodPlace`, then B is deleted by erasing without an attempt to write a mark, then A is saved |
| `a_deletion_makes_an_old_copy_in_a_bad_place_invalid` | Save A at 0, B, C, and D at 1 to 3, and A at 4. From then on, each erase of place 0 fails. Delete A, and start with any reading of place 0. In a second case, a later program of the zeros reports an error. | A is deleted and stays empty. In the second case, the deletion ends with `NotErased` and not with `Done`. |
| `a_deletion_keeps_the_newest_copy_over_an_old_one_in_a_dead_place` | The same copies. From then on, every erase and program in place 0 fails and changes nothing. Delete A. | `NotErased`, and A opens in its newest version, also after a start |
| `more_deletions_keep_the_newest_copy_over_a_weak_old_one` | The same as `a_deletion_keeps_the_newest_copy_over_a_weak_old_one` without the start. Delete A several times, then drop a deletion, and delete A again. Delete B, and then A. | `NotErased` each time, and A opens in its newest version. After the deletion of B, A gets a mark in the place of B and stays empty. |
| `failed_erase_of_the_newest_copy_is_repeated` | With 4 projects, every write in the free place and in that of A fails. Delete A. Then the place of A works again. Delete A. | `NotErased`, and A stays. Then `NotErased` for the free place, and A is empty. |
| `unreadable_newest_copy_loses_to_a_later_write` | Save A at 0, B, C, and D at 1 to 3, A at 4, and B at 0. Erases at 1 and 4 fail and leave weak bits, and no zeros reach them. Delete A, and then C. Then delete A again or save it. Start with the copy at 4 valid. | `NotErased` for the first two deletions. A is then deleted, or opens as the version that was saved last. |
| `unreadable_unconfirmed_copy_loses_to_a_later_save` | Save B at 0, A at 1, C and D at 2 and 3, and B at 4. A save of A at 0 fails in step 7 and leaves weak bits. From then on, erases at 0 fail and leave weak bits, and programs there fail. Save D, delete C, and save A. Start with the copy at 0 valid. | `NoGoodPlace`, `NotErased`, and `Done` with the number 3 at place 2. A opens as the version that was saved last. |
| `a_deletion_keeps_the_newest_copy_over_a_weak_old_one`, `a_deletion_notices_that_zeros_over_an_old_copy_are_ignored` | The same copies. In place 0, each erase fails and leaves weak bits, and no zeros reach the place. In the second test, the programs report a success. Delete A, and start with the copy at 0 valid. | `NotErased`, and A opens in its newest version |
| `a_drop_after_zeros_that_do_not_hold_keeps_a_version` | Save A at 0. Cut the next save of A at 1 in step 7, and start with an invalid confirmation. Zeros over the header at 1 now hold only until the next start. Save A again, and drop the save after each number of steps in turn. Start with every weak bit at 1 as before the zeros, and save B. Start with the header or the confirmation at 1 invalid, if it is still weak. | A always opens in one of its versions |
| `a_drop_after_a_failed_erase_keeps_the_saved_version` | Save A at 0. Cut the next save of A at 1 in step 7, and start with an invalid confirmation. From then on, every erase of place 1 fails. Save A again, and drop the save right after the failed erase. Start, and save B. | A opens as the version of place 0 |
| `a_header_that_becomes_valid_during_a_cleaning_is_kept` | The header of B at 4 cannot be read at first. Save A, and let that header read as valid after each of the first writes of the cleaning in turn. | B is kept |
| `a_damaged_newer_copy_is_replaced_only_with_permission` | With 4 projects, the newest copy of A reads as damaged, and A shows its older version. Save B without and with `replace`. Repeat it with a deletion of B. | First `DamagedCopy` for the copy of A, which stays unchanged, also with a `replace` for a copy of A that has another sequence number or another body, then `Done` |
| `cleaning_is_repeated` | Drop a save after the first erase of its cleaning, and save again | The second save cleans every free place without a valid header |

Two sequences have two interruptions and show the gap of Section 7.3. The third one has no interruption and shows the gap of Section 7.4. Their tests record the present result, so that a change of the protocol that closes a gap is noticed:

| Test | Sequence | Result |
| --- | --- | --- |
| `gap_other_save_loses_project` | Save A at 0. Cut the next save of A at 1 in step 7, and start with an invalid confirmation. Cut a further save of A at 1 in the zeros of step 1, and let the copy read as valid. Save B, which takes place 0. Start with the copy at 1 invalid. | A is lost or damaged |
| `gap_old_version_returns` | In one session, save A at 0 with an error in step 7, at 1 without a fault, and at 2 with an error in step 7. The confirmation at 0 reads as invalid and the one at 2 as valid. Save B, which passes over the failed place 0 and takes place 1. Start with the opposite readings. | A opens as the version of place 0, although the one of place 1 was reported as saved |

## 11. Order of the Work

1. `counts`, `number`, `code`, `crc`, `header`, and `project` with its catalogue.
2. The encoder and the decoder, with the round trips, the damaged input, and the example files.
3. The store with the simulated flash and the power cuts.
4. The implementation of `ProjectFlash` in `vave-hal`, in M5. It makes the allow-list of the firmware non-empty, so the check that no image links flash code changes with it (Section 11.3 of `docs/design/recovery-core.md`).

The first playable version has the list with all 4 projects (proposal). The store supports them from the start, and the choice at power-on (OD-60) needs the list anyway.

## 12. Open Questions

Questions for the owner:

1. Is it right that a project with a missing recording opens, and that only the notes of that recording are silent (Section 3.2)? This is the proposal. The alternative is to refuse the project and to name the recording. How samples get onto the unit is question 5 in Section 10 of `docs/design/architecture.md`.
2. Is it right that an older firmware refuses a project that a newer one saved? This is the proposal. The alternative is to open it without the unknown parts, which the next save would delete.
3. May stored test projects be lost until version 1 is fixed (Section 8)? This is the proposal.
4. Do the allowed characters of a name (Section 5.2), the messages after a save (Section 7.2), and the content of the list (Section 7.8) suit the owner?

Technical questions:

5. Do the data sheets of the P25Q80H and the UC25HQ80 describe the exact chips of the FM-1? Their identifiers, 85 60 14 (page 50 of [P25Q80H]) and B3 60 14 (page 14 of [UC25HQ80]), match those in Section 4.2 of `docs/research/hardware.md`, where the unit has the second one. That supports the chips but does not prove the variant.
6. Does `bytes` return new data directly after a write, or does the cache have to be cleared first? A test in M5 settles this, before the first build that saves.
7. Do the modules of `vave-engine` stay within the counts of Section 4? `Catalogue::new` answers this at compile time.
8. Do the two flash chips behave as Section 7.3 assumes after an interrupted erase or program? In particular, can an interrupted erase disturb other sectors, as [AN500] says of other chips, how large is the block concerned, and does a second, complete erase end the disturbance? Section 7.4 says what the store does about a disturbed copy, and where its limit is.
9. Below which battery count does the firmware refuse to save (Section 7.3)? The flash gate uses 565 for a flash (Section 8.1 of `docs/design/device-access.md`), which may be stricter than a save needs. A measurement on the unit in M5 can settle it.
10. May the two flash chips program zeros over a header page that holds data, before every erase of its sector (Section 7.2)? The application note that [P25Q80H] names could answer it for one chip. A test on the unit in M5 can show how the chip of the unit behaves:
    - After the zeros, read the header page many times, also after a restart. Every read has to give zeros, because a weak bit shows only in some of them.
    - Read the confirmation page, the rest of the sector, and the neighbouring sectors as well. Nothing there may have changed.
    - Cut the power during the zeros, at different moments, and read the same areas again. Only the header page may differ.

Later questions for the owner:

11. Does the design of Section 7.9 for switching projects during playback (OD-118) suit the owner? The second project needs memory of its own, because it no longer fits into the free part of the 48 KiB of the open project. Also, an old project with changes blocks the next switch until playback stops. The alternative is a short pause for each load.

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
| `DamagedCopy` | Nothing is saved or deleted, because the only room holds a damaged newer version of another project | Agree to replace that version, or keep it and delete another project |
| `NotErased` | A place with an old copy takes neither an erase nor zeros. The project is still there if the old copy was an older version of it, and otherwise it may come back after a restart (Section 7.5). | Delete it again. Until the next restart, that cannot bring back an older version. If the place stays bad, the project may never be deleted for good. An attempt after a restart can remove the newest version, and an older one may then come back at a later start. |
| No intact copy | The project slot shows as damaged, and its bytes stay | Try again after a restart, or delete or replace the project |
| Bad flash place | After a failed erase in the cleaning, the save uses another place. If a write fails later, that save fails and the next one uses another place. If no other place is free, every save fails with `NoGoodPlace`. | Save again, or delete another project to make room |
| Refused project | The open project stays, and the screen shows the fault | A firmware that knows the content |
| Failed save | The stored project is the old or the new one (Section 7.2), and the project stays open in RAM | Save again, which uses another free place if there is one |

Projects survive the flashing of a new build only if its package stays below `0xC8000`. The gate allows a package up to `0xDC000` (Section 8.1 of `docs/design/device-access.md`), so a package that reaches into the store would overwrite projects without a warning. A check for this belongs in the gate before the first build that saves (proposal).

Before the first save, the store may hold data of an earlier firmware. Without a valid header, its places count as free.

## 15. References

The repository does not hold these documents.

- [AN500] Renesas Electronics, "NOR Flash Memory Erase Operation", AN500, Rev. A1, 2024-02-13, Section 5, pages 11 and 12, and Section 6.2, pages 15 and 16, <https://www.renesas.com/en/document/apn/nor-flash-memory-erase-operation>.
- [AT25DF641A] Renesas Electronics, "AT25DF641A 64-Mbit, 2.7V Minimum SPI Serial Flash Memory with Dual-I/O Support", 8793G-DFLASH-02/2022, <https://datasheet.octopart.com/AT25DF641A-MH-T-Renesas-datasheet-181189479.pdf>.
- [ESP-4061] GitHub user `igrr`, comments on issue 4061, "Writing files with SPIFFS no longer working for ESP-01", ESP8266 Arduino core, 2018-01-22, 2018-02-09, and 2018-02-13, <https://github.com/esp8266/Arduino/issues/4061#issuecomment-359434025>, <https://github.com/esp8266/Arduino/issues/4061#issuecomment-364321045>, and <https://github.com/esp8266/Arduino/issues/4061#issuecomment-365139415>.
- [ESP-CORE] ESP8266 Arduino core, `cores/esp8266/Esp.cpp`, function `spi_flash_write_puya`, revision 7d5a4ce, <https://github.com/esp8266/Arduino/blob/7d5a4cec8f4639177995bd15f583a922ecd2f793/cores/esp8266/Esp.cpp>.
- [P25Q80H] Puya Semiconductor (Shanghai) Co., Ltd, "P25Q80H Ultra Low Power, 8M-bit Serial Multi I/O Flash Memory Datasheet", V1.7, 2021-01-01, <https://www.puyasemi.com/download_path/%E6%95%B0%E6%8D%AE%E6%89%8B%E5%86%8C/Flash%20%E8%8A%AF%E7%89%87/P25Q80H_Datasheet_V1.7.pdf>.
- [UC25HQ80] UCUN Technology, "UC25HQ80 Ultra Low Power, 8M-bit Serial Flash Memory with Dual, Quad SPI", Version 1.2, 2022-01-04, <http://www.ucuntech.com/uploads/20220324/d8602ea203b2303c2162d067ce715c4c.pdf>.
