# Roadmap

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-24 |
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

The owner and the agents plan the screens and controls together after the first flash of this project's firmware, which is the bootstrap session of M4 (OD-48). This work runs beside the rest of M4 and M5, because M6 needs its result. Settling the interface modes (OD-34) in the same work is a proposal. The planning also takes up the idea of tetrapod blocks and a breakwater on the screen (OD-54).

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

`docs/design/benchmark.md` proposes how each question is measured, and which result leads to which decision. The first bootstrap session does not wait for the benchmark, which needs a second one (proposal).

Question 9 is a point for the first session on the unit. The first image has neither the interface nor the sequencer, so its answer is only an upper limit, and M5 has to repeat the measurement. No image measures it yet.

If the answers show that the plan does not fit, sound design depth comes first (OD-5). The first step is then a control tick of 64 frames (OD-51), which removes no feature, the second is one drum track instead of two (OD-52), and the third is fewer voices. Section 5.3 of `docs/design/benchmark.md` gives the whole order.

## 5. First Playable Version

The owner chose a thin slice of everything:

- 4 tracks (OD-4), with the sampler, the drum kit, and the virtual analogue synthesizer.
- A step sequencer with one looping clip per track (OD-36, OD-46) and values per step.
- A few modulators.
- Glide for the synthesizer, with two curves (OD-47).
- The clean filter and distortion as inserts.
- Shared delay and reverb.
- A basic mixer.
- Saving when stopped, and only on request (OD-59).
- Several projects (OD-58) and the choice of one at power-on (OD-60). The owner decided on both features, and having them already in this version is a proposal.

`docs/design/engine.md` proposes the design of the instruments, inserts, sends, and mixer for this version.

One design constraint applies to M6 and adds no feature to the owner's list (proposal). The first project format and engine interface hold pitch as a scale degree or a note, plus a fine offset (PROP-13 in Section 5 of `docs/design/architecture.md`), so that later tunings need no format change. `docs/design/project-format.md` specifies the format.

## 6. Later Features

Swing, live recording, and the external clock come right after the first playable version (OD-46). The note effects come after them. The rest of the order is a proposal, except inside the rows marked as the owner's order.

| Group | Content |
| --- | --- |
| Timing and recording | Swing, live recording, and the external clock, right after M6. Micro-timing, step recording, continue, and jumps come with them (proposal). |
| Note effects | The core effects of OD-25, with the tunings of OD-30 and OD-31, for the synthesizer. The rhythm effects of OD-33 for the drum kit and the sampler. Bouncing repeats come later than the core effects (OD-26). The proposed order of the core effects is the one in which OD-25 lists them. |
| Arrangement | 4 clips per track (OD-37) and 4 scenes (OD-56). Key and mode per scene need the scenes, so they arrive here and not with the note effects (OD-32). A scene has no tuning, because tuning is only a note effect of each track (OD-45). |
| Insert effects | Compressor, gate, multiband EQ, and ring modulation. `vave-engine` already has them (Section 8.1 of `docs/design/engine.md`), so only their screens are left. |
| Filters | Acid or dirty, then comb, formant, and phaser (owner's order) |
| Synthesizer engines | FM, then wavetable (owner's order), and physical modelling as the fourth engine (OD-57) |
| Glide | An adjustable glide curve (OD-47) |
| Master chain | EQ, compressor, and limiter in full. A safety limiter comes before the first audible build, and M4 needs no audible build (proposal). |
| Modulation | More modulator types, first the envelope follower (OD-44) |
| Sidechain | For the compressor, the gate, and the envelope follower |
| USB audio | 4 stereo tracks beside the master |
| Storage | Saving during playback. Several projects (OD-58) and the choice at power-on (OD-60) also belong here if the owner refuses the proposal of Section 5. |
| Experiments | Spectrum display on the FFT unit, then time-stretch |

The owner suggested effects for a performance mode on 2026-12-22. They are a possible later feature, and the details are open (question 14 in Section 10 of `docs/design/architecture.md`).

On 2026-12-23 the owner offered to develop some presets once the interface is in good shape. A preset saved separately from a project is a proposal, and no design for it exists.

A web tool is a later feature. The owner named the first four of its features on 2026-12-23:

- Export projects from the unit in the DAWproject format. The owner called this a nice-to-have.
- Export projects in a format that can be put back onto the unit.
- Edit presets.
- Change the samples that are loaded on the unit.
- Match a drum sound to a recording. The user drops a drum sample into the tool, and an optimizer on the computer finds the closest settings of the drum engine. The user can then put these settings on the unit, which receives only the parameter values. An agent proposed this feature, and the owner agreed on 2026-12-24.

No design for the tool exists, and its place in the order is open. Changing samples depends on question 5 in Section 10 of `docs/design/architecture.md`, which asks how samples get onto the unit. Matching a drum sound depends on the optimizer that fits the project's own 808 and 909 sounds, and how close the matches come is an open question.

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

1. Does the owner still want a recovery dongle, for a damaged boot area? No milestone waits for it.
2. Does writing a whole application from the Raspberry Pi 2 work with the unit (question 1 in Section 11 of `docs/design/device-access.md`)? If it does not, the x86-64 fallback computer takes over.
3. What does the owner want next after the note effects?

## 9. Security Considerations

The roadmap adds no attack surface. It orders the work so that the backups, M-Bootloader with a tested REC button, and the recovery core exist before the first build of this project reaches the unit.
