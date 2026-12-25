# Roadmap

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-25 |
| Applies to | The order of the work, from the repository to the full feature set |

## Abstract

The work starts with the repository, a toolchain proof, and a safe way to recover the unit. A benchmark on both cores then decides how much sound design fits. A thin slice of the whole instrument follows, and later milestones deepen it.

## 1. Introduction

The owner decided the milestones, their order, and the content of the first playable version on 2026-12-22, and added glide to that version on 2026-12-23 (OD-46). The acceptance criteria, the work on the recovery core before M4, the place of the battery answer, the bootstrap sessions, and the limits on flashing that Section 3 states are proposals. Section 6 marks the parts of its order that the owner decided. OD numbers refer to Section 3 of `docs/design/architecture.md`.

Progress is recorded in Project Status of `AGENTS.md`, never here.

## 2. Terminology

- milestone: A group of work with acceptance criteria that can be checked.
- first playable version: The first firmware that makes music with all parts of the instrument present in a simple form.

Section 2 of `docs/design/architecture.md` defines the musical and technical terms.

## 3. Milestones

| Milestone | Goal | Needs | Accepted when |
| --- | --- | --- | --- |
| M1 | Repository and documents | - | `just check` passes in CI, and the founding documents are on `main` |
| M2 | Toolchain proof in the emulator | M1 | A Rust image built from a pinned toolchain boots in the emulator, plays a tone, and logs. A DSP test gives the same result on the host and as target code. |
| M3 | Backups and M-Bootloader | The owner | Every step of Section 7 of `docs/design/device-access.md` has passed: the backups match, M-Flasher accepts a backup for a restore, and REC at power-on reaches download mode with M-Bootloader |
| M4 | Benchmark on both cores | M2, M3, the recovery core with its emulator tests, and the switch to 320 MHz | The recovery functions have worked on the unit, and the questions of Section 4 have measured answers in a research document |
| M5 | Hardware platform | M4 | Audio, controls, screen, storage, USB audio, and recovery run together for an hour with no missed block |
| M6 | First playable version | M5 | Section 5 is complete within the budget of the architecture document |
| M7 and later | Remaining features | M6 | Set per feature |

M3 does not depend on M2, so the two can run side by side.

The owner and the agents plan the screens and controls together (OD-48), and `docs/design/interface.md` records the results. This work waits for no milestone and runs beside M3 to M5, because M6 needs its result. Settling the interface modes (OD-34) in the same work is a proposal. The planning also takes up the idea of tetrapod blocks and a breakwater on the screen (OD-54).

The owner judges the interface on the unit and not on the published page (OD-133). The project therefore proposes to build a firmware with the interface for the unit before further work on the page. It takes the drivers for the screen and the controls from M5, and waits for neither the rest of M4 nor the rest of M5.

This firmware needs a new bootstrap session (Section 5.2 of `docs/design/device-access.md`). The owner has to approve the session and be present. A build with sound is an audible build, so the owner has to approve each one in the current session and be present (SAFE-20 in Section 4 of the same document).

The page still has to show filled chops in the sampler (OD-134), and it may use the real recordings for them (OD-137). Section 1 of `docs/design/interface.md` says what has to change before that.

The recovery core, the switch to 320 MHz, and the build gate are built after M2 and tested in the emulator before M4 flashes anything. The clock switch is a separate change that follows the recovery core. The flash allow-list stays empty until the firmware saves something. Sections 8 and 9 of `docs/design/device-access.md` state the requirements, `docs/design/recovery-core.md` specifies the recovery core, `docs/design/clock-and-status.md` the clock switch, and `docs/design/flash-gate.md` the build gate.

The first images for the unit, in M4, also answer the status request, which returns the battery count (OD-35 and PROP-17 in `docs/design/architecture.md`, and Section 4 of `docs/design/clock-and-status.md`). From then on the unit stays connected for long periods, and an agent needs the answer to decide when to charge it.

M4 starts with a bootstrap session in the owner's presence, because its first image is the first build of this project on the unit. That session triggers each recovery function on the unit (Section 5.2 of `docs/design/device-access.md`). Agents flash test builds without the owner only after it has succeeded and the owner has recorded the result in the attestation (Section 8.2 of the same document). A later change to the recovery core, or to a file that it depends on, needs another bootstrap session in any milestone.

From M4 on, the unit is connected to the recovery computer, which is the Raspberry Pi 2, while builds are flashed and tested. Section 5.4 of `docs/design/device-access.md` states the conditions for writes from it. Every audible build needs the owner's approval and presence (SAFE-20 in Section 4 of `docs/design/device-access.md`).

## 4. Benchmark Questions

1. How many cycles do an oscillator, a filter, a compressor, and an EQ cost per block, on each core?
2. What do 4 tracks, the maximum (OD-4), with 3 inserts each cost?
3. Does the unit run both cores without errors at 320 MHz, and at 360 MHz if the owner approves that test?
4. How fast does code read compressed samples from flash while code also runs from flash?
5. What does a 1,024-point FFT cost from Rust, with the wait included?
6. How large is the image?
7. Do 64-bit multiplies beside 16-bit and 32-bit loads fail on this unit at 320 MHz, and what does the workaround in Section 9 of `docs/design/device-toolchain.md` cost?
8. What do a modulator, the common phase of a slot per voice, a connection, and a target or lane cost per control tick (proposal)? Section 6 of `docs/design/modulation.md` gives only counted instructions.
9. How much of a block can CPU0 give to rendering? The division between the cores assumes 40% (Section 5.6 of `docs/design/benchmark.md`).

The timing program has answered parts of these questions before M4, on CPU0, in RAM, and at 48 MHz (Section 2.2 of `docs/research/hardware.md`). No question has its full answer:

| Question | Measured | Missing |
| --- | --- | --- |
| 1 | The oscillator, the filter, and the EQ alone, and the compressor as a part of the loads | CPU1, 320 MHz, and the cache |
| 2 | The full load, the busy load, and one track of each instrument with its 3 inserts, all on one core | The split between both cores, 320 MHz, the cache, and samples in flash |
| 8 | The modulation of a full load, and one track with 8 voices | The cost of each modulator, connection, and target |
| 3 to 7, and 9 | Nothing | Everything |

`docs/design/benchmark.md` proposes how each question is measured, and which result leads to which decision. The first bootstrap session did not wait for the benchmark, which needs a session of its own (proposal).

Question 9 is a point for a later session on the unit, because no image measures it yet. An image without the interface and the sequencer gives only an upper limit, so M5 has to repeat the measurement.

If the answers show that the plan does not fit, sound design depth comes first (OD-5). The first step is then a control tick of 64 frames (OD-51), which removes no feature, the second is one drum track instead of two (OD-52), and the third is fewer voices. Section 5.3 of `docs/design/benchmark.md` gives the whole order.

## 5. First Playable Version

The owner chose a thin slice of everything:

- 4 tracks (OD-4), with the sampler, the drum kit, and the virtual analogue synthesizer.
- A step sequencer with one looping clip per track (OD-36, OD-46) and values per step.
- Step recording, which is the main way to enter a melody (OD-76). Having it already in this version is a proposal.
- A chance for each note, which `vave-seq` already plays (proposal).
- A few modulators.
- Glide for the synthesizer, with two curves (OD-47).
- The clean filter and distortion as inserts.
- Shared delay and reverb.
- A basic mixer.
- Saving when stopped, on request and by default when the user opens another project (OD-59).
- Several projects (OD-58) and the choice of one at power-on, or an empty project if none is saved (OD-60). The owner decided on both features, and having them already in this version is a proposal.

`docs/design/engine.md` proposes the design of the instruments, inserts, sends, and mixer for this version.

One design constraint applies to M6 and adds no feature to the owner's list (proposal). The first project format and engine interface hold pitch as a scale degree or a note, plus a fine offset (PROP-13 in Section 5 of `docs/design/architecture.md`), so that later tunings need no format change. `docs/design/project-format.md` specifies the format.

## 6. Later Features

Swing, live recording, and the external clock come right after the first playable version (OD-46). The note effects come after them. The rest of the order is a proposal, except inside the rows marked as the owner's order.

| Group | Content |
| --- | --- |
| Timing and recording | Swing, live recording, and the external clock, right after M6. Micro-timing, continue, and jumps come with them (proposal). |
| Note effects | The core effects of OD-25, with the tunings of OD-30 and OD-31, for the synthesizer. The rhythm effects of OD-33 for the drum kit and the sampler. Bouncing repeats come later than the core effects (OD-26). The proposed order of the core effects is the one in which OD-25 lists them. |
| Arrangement | 4 clips per track (OD-37) and 4 scenes (OD-56). Key and mode per scene need the scenes, so they arrive here and not with the note effects (OD-32). A scene has no tuning, because tuning is only a note effect of each track (OD-45). |
| Sampler | The sampler engines and features of OD-144. Section 4.2.7 of `docs/design/engine.md` describes them and says under which condition they fit. The proposed order is the larger record of a stored chop (Section 5.4 of `docs/design/project-format.md`), then the reader with reverse, both loops, and the speed limit, then the movable start and Crunch, then Stretch (OD-141), Freeze, the keys mode, and Cycle. Section 8 of `docs/design/project-format.md` says why the record comes first. |
| Insert effects | Compressor, gate, multiband EQ, and ring modulation |
| Sends | One free effect for each of the two sends, with delay and reverb at the start (OD-113). The free effects replace the fixed delay and the fixed reverb of the engine and the stored format. The format should change before its version 1 is fixed (proposal, Section 8 of `docs/design/project-format.md`). |
| Filters | Acid or dirty, then comb, formant, and phaser (owner's order) |
| Synthesizer engines | FM, then wavetable (owner's order), and physical modelling as the fourth engine (OD-57) |
| Glide | An adjustable glide curve (OD-47) |
| Master chain | EQ, compressor, and limiter in full. A safety limiter comes before the first audible build, and M4 needs no audible build (proposal). |
| Modulation | More modulator types, first the envelope follower (OD-44) |
| Sidechain | For the compressor, the gate, and the envelope follower |
| USB audio | 4 stereo tracks beside the master |
| Storage | Saving during playback. Switching projects without stopping the music, for which memory is already reserved (OD-118, and Section 7.1 of `docs/design/architecture.md`). Several projects (OD-58) and the choice at power-on (OD-60) also belong here if the owner refuses the proposal of Section 5. |
| Experiments | Spectrum display on the FFT unit, then a time-stretch with it (PROP-11 in Section 5 of `docs/design/architecture.md`) |

On 2026-12-24 the owner confirmed live recording for melodies: "Definitely do keep live recording in the roadmap that also is an essential feature for recording melodies so that should come later." The owner may also want live recording for drums, and for breaks with the sampler: "just add this to the roadmap and then we will consider how to do it later." How that works is open.

The owner suggested effects for a performance mode on 2026-12-22. They are a possible later feature. The owner has put off choosing them, so the details are open (question 14 in Section 10 of `docs/design/architecture.md`).

A time signature for each project is a possible later feature. The owner said on 2026-12-24: "ideally we could let be set for project [...] it could instead just be a roadmap thing to consider as far as feasibility goes later on."

`vave-seq` can already play music in other time signatures, because a clip has 1 to 64 steps of several lengths. Only the bar is fixed at 4 quarter notes (Section 4 of `docs/design/sequencer.md`). The launch quantization and the length of a new clip use it. A time signature would take about 2 bytes in the project format (estimated). Reserving them before the first project is saved would avoid a later change of the format (proposal).

On 2026-12-24 the owner named two uses for computing power that is left. The measurement on the unit (M4) shows whether any is. Neither use is decided:

- A fourth effect slot for each track: "whether we can add a fourth effect slot to each track as that would suit the theme of four very nicely."
- Animations: "Alternatively, we may also want to consider whether we want to use some of the compute budget for the purposes of adding animations or other kinds of graphical sugar to the UI."

The stored format should reserve the fourth effect slot before its version 1 is fixed (proposal, Section 8 of `docs/design/project-format.md`). Adding the slot later would then need no change of the format.

On 2026-12-25 the owner wished for note effects that differ between the instruments of a drum kit: "ideally, we can have different note fx per drum instrument". This is not decided, and its cost is not known. The present design has one chain of note effects for each track (Section 6.5 of `docs/design/architecture.md`).

On 2026-12-23 the owner offered to develop some presets once the interface is in good shape. A preset saved separately from a project is a proposal, and no design for it exists.

A web tool is a later feature. The owner named the first four of its features on 2026-12-23:

- Export projects from the unit in the DAWproject format. The owner called this a nice-to-have.
- Export projects in a format that can be put back onto the unit.
- Edit presets.
- Change the samples that are loaded on the unit.
- Match a drum sound to a recording. The user drops a drum sample into the tool, and an optimizer on the computer finds the closest settings of the drum engine. The user can then put these settings on the unit, which receives only the parameter values. An agent proposed this feature, and the owner agreed on 2026-12-24.
- Follow a tutorial in the browser beside the unit. The web tool would keep the state of the tutorial through USB communication. The owner named this on 2026-12-24 as an idea for later, while brainstorming, and has not decided on it.

No design for the tool exists, and its place in the order is open. Changing samples depends on question 5 in Section 10 of `docs/design/architecture.md`, which asks how samples get onto the unit. Matching a drum sound depends on the optimizer that fits the project's own 808 and 909 sounds, and how close the matches come is an open question.

The demo project of OD-60 depends on the export of projects in a format that can be put back onto the unit. The owner makes it once this export exists.

For the tutorial, the firmware would have to report over USB which screen is open and which controls are used. No message for this is designed.

An Android app is a later feature that follows the web tool (OD-142). Its functions are similar to those of the web tool, and it also records live sessions to the storage of the phone. The recording needs the stereo USB audio of M5. Recording each track separately, which is not decided, would also need the 4 stereo tracks of the group "USB audio" in the table above.

No design for the app exists. Questions 4 to 8 in Section 8 are open, and question 8 asks which toolkit to use.

## 7. Risks

| Risk | Effect | Response |
| --- | --- | --- |
| Three inserts on four tracks exceed the processor | Less depth than planned | Measure in M4, before the engine is built. On one core at 48 MHz, the slowest load takes more cycles than both cores may use at 320 MHz (Section 5.5 of `docs/design/benchmark.md`), so the cuts of Section 4 are likely. |
| The compiler produces wrong code | Faults that look like bugs in the firmware | Compare host and target results, pin versions, keep crates portable |
| CPU1 of this unit is unreliable | One core for audio | Test in M4, keep a fallback with fewer voices |
| The image grows beyond its share of flash | Fewer samples or projects | Report the size in CI from M2 on |
| The boot area is damaged, and M-Bootloader with it | The unit does not start, and REC does not help | Agents never write the boot area, each build is checked for flash code, and only a recovery dongle can help afterwards |
| A recovery function fails on the unit | No unattended flashing | The owner recovers the unit with REC at power-on, and the corrected recovery core goes through a new bootstrap session |

## 8. Open Questions

Nobody has checked the answers to questions 4 to 7.

1. Does the owner still want a recovery dongle, for a damaged boot area? No milestone waits for it.
2. Does writing a large application from the Raspberry Pi 2 work with the unit? One of 20 KiB did (question 1 in Section 11 of `docs/design/device-access.md`). If a large one does not, the x86-64 fallback computer takes over.
3. What does the owner want next after the note effects?
4. Do USB audio and USB MIDI run at the same time without faults between the unit and an Android phone?
5. Does an Android phone charge the unit through the USB cable, and if so, how fast does that empty the phone?
6. Does Android record more than two channels from a USB device through its usual audio interface? Recording each track separately in the Android app depends on this.
7. Can the web tool run in a browser on Android?
8. Which toolkit draws the web tool and the Android app? On 2026-12-25 the owner said: "Making the web and android apps with slint would be cool". After an agent named the limits of Slint on the web, the owner said: "Maybe just android for slint. Leave it open for now". Slint supports Android apps written in Rust [SLINT-ANDROID]. On the web it draws into a canvas, where accessibility features such as screen readers are not available [SLINT-WEB].

## 9. Security Considerations

The roadmap adds no attack surface. It orders the work so that the backups, M-Bootloader with a tested REC button, and the recovery core exist before the first build of this project reaches the unit.

## 10. References

- [SLINT-ANDROID] Slint documentation, page on Android, read 2026-12-25, <https://docs.slint.dev/latest/docs/slint/guide/platforms/mobile/android/>.
- [SLINT-WEB] Slint documentation, page on the web platform, read 2026-12-25, <https://docs.slint.dev/latest/docs/slint/guide/platforms/web/>.
