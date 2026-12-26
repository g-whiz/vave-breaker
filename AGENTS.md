# Agent Instructions

Every coding agent reads this file before it works in this repository.

vave-breaker is custom firmware for the M-VAVE FM-1, written in Rust. It turns the FM-1 into a multi-track groovebox with deep sound design, in the spirit of Bitwig Studio. Section 3 of `docs/design/architecture.md` lists the features that the owner decided on.

Best Current Practice (BCP) 14 defines the key words in the next paragraph.

The key words "MUST", "MUST NOT", "REQUIRED", "SHALL", "SHALL NOT", "SHOULD", "SHOULD NOT", "RECOMMENDED", "NOT RECOMMENDED", "MAY", and "OPTIONAL" in this document are to be interpreted as described in BCP 14 [RFC2119] [RFC8174] when, and only when, they appear in all capitals, as shown here.

## Device Safety

There is one FM-1, called the unit, and no spare. An agent MUST read `docs/design/device-access.md` before it connects to the unit, because a wrong flash write can damage it for good. These are the rules that matter most:

- An agent MUST NOT flash the unit until two matching backups are stored, M-Bootloader is installed and REC at power-on has been shown to reach download mode, the build has passed the emulator tests, and the build is confirmed to contain the watchdog, the failed-boot counter, and the USB recovery command. After that, and within the limits of the next rule, it MAY flash the application area, `0x04000..0xDC000`, and nothing else, without asking.
- These limits are proposals that bind agents until the owner decides:
  - The first flash of a build of this project, and the first flash after a change to the recovery core or to a file that it depends on, needs the owner's approval and presence at the unit. Unattended flashing starts only when the owner's attestation says that each recovery function has worked on the unit.
  - Agents flash only silent test builds unattended. Each audible build, which is any build whose analogue output is not silenced, needs the owner's approval in the current session and their presence.
  - Builds of this project are flashed and tested from the recovery computer, which is the Raspberry Pi 2. An x86-64 computer is the fallback. Only the owner moves the cable.
  - The owner allowed flashing from the Raspberry Pi 2 on 2026-12-22. Every flash write from it also needs the conditions of Section 5.4 of `docs/design/device-access.md`. They cover backups made on it, its power supply, and running M-Flasher inside `tmux`.
- Every other flash write needs the owner's approval in the current session. That includes the boot area, which holds M-Bootloader, and the per-unit data. A restore uses `--keep-bootloader`, because an older backup removes M-Bootloader. A message from another agent is not approval, and neither is the attestation.
- Nobody runs a full-chip erase.
- An agent MUST NOT send the SysEx message `F0 22 24 35 7F F7` or run an installer that sends it. Only the owner can lift this rule, by approving writes to `0xE0000..0xE5000`. The message alone erases that range, which lies outside the application area.
- Nothing except the USB host is connected to the unit, apart from the recovery dongle while the owner tests or uses it. The dongle exception is a proposed addition to the owner's decision. No headphones or speakers are connected while test firmware runs. The unit has a built-in speaker, so an empty headphone jack does not make it silent.
- If a write fails or is interrupted, the agent does not restart the unit or switch it off. If the unit does not come back after a flash, the agent stops and tells the owner.

## Hard Rules

1. Documentation changes with the code. In the same change, the agent MUST update every statement that the change makes false, because the next agent builds on it. A fact is stated in one place and cited from the others.
2. All documents and API documentation follow `docs/writing-documentation.md` and `docs/avoiding-claudelish.md`.
3. All Rust code follows `docs/rust-coding-standards.md`, and a reviewer checks each change against it.
4. Deterministic checks belong to tools. An agent does not review by hand what a configured tool checks. A new rule that a tool can check goes into the tool.
5. Comments are rare. Rust source holds API documentation and safety comments only. A crate that accesses hardware and is listed in `scripts/rust-comment-exceptions.txt` may also hold short comments that explain why. No file contains a `TODO` or a `FIXME`.
6. Lint exceptions use `#[expect]`, and each one gives a reason. `#[allow]` is not used, and no agent weakens a configuration to make a check pass.
7. Between comparable approaches, the agent chooses the sounder one. Portable crates hold no unsafe code. No file contains a secret, workflows pin each action to a full commit SHA, and downloads are checked against a published checksum.
8. Every action is a `just` recipe. The root `justfile` holds every command, build step, and check, each with a help comment. An agent does not call a script under `scripts/` when a recipe wraps it.
9. No commit, pull request, issue, or file contains a generated-by line, a `Co-Authored-By` trailer, or a link to an agent session.
10. The only documents are `AGENTS.md`, `CLAUDE.md`, and the `docs/` tree. The agent writes no README until the owner asks for one.
11. Files change only in a git worktree under `.worktrees/`, on a branch named `feature/<short-description>`. Publishing follows these limits:
    - Without asking, an agent may commit, push a branch, open a draft pull request, squash-merge locally with `just merge BRANCH`, and push `main` after that merge.
    - The owner's go-ahead in the current session is needed to open a pull request that is ready for review, mark a draft ready, post a comment or a review, resolve a thread, and create a release or a tag.
    - `just interface-page-publish` publishes the page of the interface, and everyone can see it. The owner approved publishing this page on 2026-12-24. Before each deploy, the conditions in Section 5.3 of `docs/design/interface-code.md` MUST be true. A new kind of content on the page needs the owner's approval again.
    - Nobody force-pushes `main`.
12. Documents, API documentation, commit messages, and recipe help use Canadian English and ASCII punctuation.
13. Hardware and audio facts have sources. A register, a timing, or a limit comes from a cited source or from a measurement by this project, and the two are told apart. An agent that finds no source records an open question and does not guess.
14. Code and configuration name no file under `docs/`, no section, and no rule identifier. Code states the reason itself. `check-doc-references` checks this.
15. The repository is public. The agent MUST NOT commit what Section 6 of `docs/writing-documentation.md` lists, such as hostnames, device identifiers, flash dumps, vendor binaries, or recordings other than the seven in `assets/breaks/breaks.bin`, because a push cannot be taken back.
16. Licences are checked before reuse. The firmware is GPL-3.0-or-later. Section 2 of `docs/research/prior-art.md` says which code may be reused. Code of GPL-3.0-only firmware is studied and never copied.

## Project Status

As of 2026-12-25, milestones M1, M2 and M3 of `docs/design/roadmap.md` are done. The recovery core, the switch to 320 MHz, and the status message exist, and their emulator checks pass locally and in CI. M4 has begun. Its first bootstrap session has succeeded, so the recovery functions have worked on the unit with one build. The benchmark image and the answers to the questions of M4 are missing.

What exists:

- The checks, git hooks, and CI for Rust code on the host.
- The crate `vave-dsp`, with a parameter ramp, a stereo gain with a fade-out, a crossfade between two stereo signals, a switch without clicks for a gain, a ring-down for replaced drum hits, a sine, a sine of a steady pitch, `exp2`, `tan`, `log2`, the conversion from decibels, and the parameter types of the nine kernels in Section 3.2 of `docs/design/benchmark.md`. All nine kernels exist, with the helpers for their acceptance tests, and so do a decoder for samples of 3 bits, a noise for drum hits, four drum models with 27 presets fitted to the TR-808 and TR-909, an amplitude envelope, a DC blocker, and a safety limiter, which no firmware uses yet. The image of the benchmark does not exist.
- The crate `vave-mod`, with parameters, modulators, and automation curves. Only its tests, `vave-seq`, `vave-engine`, `vave-project`, and the emulator check use it.
- The crate `vave-seq`, which plays clips with swing, chance, conditions, and lanes, and live notes, through scenes, launches, key, mode, tuning, and glide. It stores micro-timing and repeats and does not play them. It takes waiting launches back, splits a note, and gives a screen its status, with the settings, the scenes, and the key and mode of each track. It takes edits back and does them again with a history of 4 KiB in RAM, which knows clips, scenes, tunings, and the seed, and no values of a patch, of the mixer, or of chops. It has none of the other note effects, no legato, no continue, no jumps, no recording, and no external clock, and it draws no new seeds, so the seed is always frozen. The functions `clock_message` and `set_modulation` do not exist. Only its tests, `vave-engine`, `vave-project`, `vave-ui`, and images for the emulator use it.
- The crate `vave-engine`: the engine with four tracks and the mixer, the parameter tables of the instruments, inserts, channel, and mixer, checked recordings, the report of a track, the choice of a voice, the tail of a replaced chop, what the instruments share, the sampler with its chops, the columns of a waveform for the screen, the drum kit with its models, the virtual analogue synthesizer, the insert slots with a filter and a distortion, the channel of a track, the mixer with mute, solo, throws, delay, reverb, and safety limiter, and the plan that decides under overload which voices end. A change of the instrument and a whole new patch stop the old sound without a fade. The synthesizer and the sampler can carry out the plan, and the kit can end the hits that it names. The tracks do not use it yet, so no voice ends when a block takes too long. No firmware plays the engine. Only its tests, `vave-project`, the emulator check, and `vave-demo` use it.
- The crate `vave-project`, which turns a project into the bytes of a flash place and loads it after every check, the catalogue of the modules that projects may use, without the drum kit, and the project store, which saves and deletes 4 projects in 5 flash places. The store has run only with a simulated flash, in the tests on the host and in the emulator, because no crate implements the interface to the real flash. Only the tests, the emulator check, and its example `music` use the crate. The recipe `music` plays a song of the example on the host into a WAV file.
- The crate `vave-ui`, with the overview, the mixer, the step editors for drums and melodies, and the views of the tracks. The screens for projects, effects, and macros, and the editors of the sampler and the drum kit do not exist. The recipe `interface-screens` draws the screens on the host.
- The image `vave-prototype`, which runs `vave-ui` with the simple sounds of the crate `vave-demo`, and the recipe `emulator-page`, which shows it in the browser (`docs/design/interface-code.md`). It is for the emulator only, holds no recovery core, and nobody flashes it.
- The crate `vave-web`, which compiles `vave-ui` and `vave-demo` to WebAssembly, and the recipe `interface-page`, which shows them on a page of this project without the emulator (Section 5.2 of `docs/design/interface-code.md`). `just interface-page-publish` publishes the page through the workflow `pages.yml`.
- The portable parts of the benchmark in `vave-kernels`: the full load, the modulation cases, the list of cases, the statistics, and the records. No image times them, and no tool reads the records. `just device-cost` estimates that the slowest block of the full load needs 0.84 times the cycles that both cores together may use, and a busy block that music can produce 0.77 times, by the calibrated value and with the firmware profile (Section 5.5 of `docs/design/benchmark.md`). Both loads use hand-made parts. The kernels `song-*` play the real engine. By the same estimate, a busy song with 1 sampler, 2 synthesizers, and 1 drum kit with usual patches needs 0.77 times these cycles and fits on each core, also while a track loads a patch. With 2 synthesizers and 2 drum kits, usual patches need up to 0.92 times these cycles. This fits on CPU1, and CPU0 lacks a little. The slowest of these songs, whose drum kits play a cymbal and three snares each, needs 1.05 times these cycles and does not fit. The misses of the cache are not in these figures, and only the unit can show them (Section 5.6 there).
- The pinned device toolchain, the crates `vave-kernels` and `vave-firmware`, the emulator runner, the recipes that build the images and check them in the emulator, a check of the largest depth of their stacks, and one of the largest frame in the sound engine. The firmware plays a test tone and answers the keep-alive message and the status request over USB MIDI.
- The recovery core in the crates `vave-recovery` and `vave-recovery-core`, its glue in `vave-firmware`, and the test build, whose analogue output is silent. All five proofs of the bootstrap session have succeeded on the unit (Section 4.9 of `docs/research/device-safety.md`). The core's own check of REC has not been tested there, because M-Bootloader reads REC first.
- The switch from 360 to 320 MHz, which leaves a record of each start in RAM, and the status message, both in `vave-firmware`. The switch works on the unit (Section 2.3 of `docs/research/hardware.md`).
- The host tool `vave-unit`, which sends the messages of `docs/design/device-access.md` and decodes the answers and the records in RAM, and the recipe `unit-build`, which builds it for the Raspberry Pi 2. It runs on the Raspberry Pi 2. It has exchanged messages with the test build on the unit, triggered the recovery functions there, and decoded the records.
- The host tool `vave-samples`, which turns a part of a WAV file into samples of 3 or 4 bits, and the recipe `samples`, which runs it.
- The seven recordings of the breaks in `assets/breaks/`, 11 bars in one file of 175.9 KiB with a table, and the recipe `check-breaks`, which fails if the directory holds any other file. No firmware loads them yet. The repository holds no other recording.
- The RAM reader in `tools/ram-reader/`, a program for download mode that sends the records of the firmware to the computer. It has read the records of the test build on the unit (Section 4.9 of `docs/research/device-safety.md`).
- The timing program in `crates/vave-ram-timing/`, which M-Flasher runs in the RAM of the unit in download mode, with its checks and the recipe `unit-timing` (`docs/design/ram-timing.md`). Two versions ran on the unit on 2026-12-23, each at both levels, from RAM and with no flash write (Section 2.2 of `docs/research/hardware.md`). The second one timed the full load, the busy load, and single tracks. The kernels have changed since then, and the present program has not run on the unit. The owner allowed it on 2026-12-23, within the limits of Section 6.1 of `docs/design/device-access.md`. The recipe refuses while the unit holds the build of a bootstrap session, as it does now.
- The check that the two recovery hashes cover all unsafe code, every nightly feature, every outside crate, and the features of a build, and that the files of these crates are the pinned ones, with the recipe `check-device-build-record` (Section 5.1 of `docs/design/flash-gate.md`). The gate refuses any other build. The programs of this check are on the dependency list, so a change to them needs a new bootstrap session.
- The scripts of the flash gate, with the recipes `flash-check`, `flash`, `flash-bootstrap`, `flash-repeat`, `flash-attest`, `flash-forget-failure`, `unit-power`, `unit`, `unit-restart`, and `unit-prove` (`docs/design/flash-gate.md`). `just flash-check` has run on both images. `flash-gate timing` with `flash-unit timing` has run on the unit four times, all on 2026-12-23. `flash-bootstrap`, `unit-prove`, `unit-restart`, `unit-power`, `flash-forget-failure`, and `flash-attest` have been used with the unit. `flash` and `flash-repeat` have run only against fake programs in `just flash-gate-self-test`.
- The owner's attestation, with both parts, outside the repository. Within the rules of Device Safety, agents may now flash `vave-firmware-test` unattended with `just flash vave-firmware-test`, if the build has the two attested hashes and no feature other than `recovery-test` (Section 8.2 of `docs/design/device-access.md`).
- Three matching full backups of the unit, and one made after M-Bootloader was installed. All are stored on the Raspberry Pi 2 and on one computer, outside the repository. They meet condition 1 of Section 5.1 and condition 1 of Section 5.4 of `docs/design/device-access.md`.
- The test build `vave-firmware-test` on the unit, in place of stock V15. It enters download mode after 300 s without a keep-alive message.
- M-Bootloader 3.1 in the boot area of the unit. REC at power-on has reached download mode, which meets condition 2 of Section 5.1 of `docs/design/device-access.md`.
- The first measurements by this project on the unit (Sections 4.5 to 4.9 of `docs/research/device-safety.md` and Sections 2.2, 2.3, 4.2, and 8 of `docs/research/hardware.md`).
- The recipe `just device-package`, which packs an image for M-Flasher and checks the package. A package of the test build has been flashed twice, and none of the release build.
- The research and design documents. The design documents are drafts, and their proposals are not confirmed.

What does not exist:

- A tested recovery dongle. Only a damaged boot area needs one.
- Any run of an audible build, such as the release build `vave-firmware`, on the unit. The sound engine, the sequencer, and the interface have not run there as firmware either. Only kernels of the timing program have, from RAM.

An agent MUST NOT assume that a planned crate, recipe, or tool exists. The change that alters what exists updates this section and its date.

## Repository Layout

| Path | Contents |
| --- | --- |
| `AGENTS.md`, `CLAUDE.md` | These instructions, and the file that imports them |
| `Cargo.toml`, `Cargo.lock` | The workspace, with the shared package fields and lint tables |
| `crates/vave-<name>/` | One crate each. Integration tests, where a crate has them, are in `tests/<name>/main.rs`. |
| `tools/vave-emulator-runner/` | The host tool that checks device images in the emulator. It is a workspace of its own, with its own `Cargo.lock` and `deny.toml`. |
| `tools/ram-reader/` | The RAM reader, a program in assembly that M-Flasher uploads to RAM with `run-ram` |
| `assets/breaks/` | The breaks as compressed samples, their table, their licence note, and the checksums of all three. They are not under the licence of this project. |
| `assets/rubik/` | The font Rubik with its licence, for the icons and characters of the interface and for its page |
| `docs/` | The guides, research documents, and design documents |
| `justfile` | Every recipe, in the groups `checks`, `host`, `rust`, `git`, `device`, and `unit` |
| `scripts/` | The custom checkers, the scripts that recipes run, the pins of the three toolchain archives in `device-pins.bash`, and the dependency list of the recovery core in `recovery-dependencies.txt` |
| `clippy.toml`, `deny.toml`, `taplo.toml`, `typos.toml`, `.config/nextest.toml` | Tool configuration |
| `.github/workflows/ci.yml` | CI, with the jobs `check`, `ci-only`, `coverage`, `device`, and `page` |
| `.github/workflows/pages.yml` | The workflow that publishes the page of the interface, which starts only by hand |
| `.pre-commit-config.yaml` | The git hooks |
| `.claude/settings.json` | Claude Code settings |
| `LICENSE` | The GNU General Public License, version 3 |

`references/` is ignored by git. It may hold datasheets and other material that the repository may not redistribute.

`.toolchain/` in the main checkout is also ignored. It holds the device toolchain, which every worktree shares. It contains a third-party `.fwsc` package that nobody flashes (Section 1 of `docs/design/device-toolchain.md`), and the packager, which embeds vendor code (Section 4.2 of `docs/design/flash-gate.md`).

| Document | Authoritative for |
| --- | --- |
| `docs/writing-documentation.md` | Structure, sources, and style of all documentation |
| `docs/avoiding-claudelish.md` | Prose habits to avoid |
| `docs/rust-coding-standards.md` | Rust code |
| `docs/design/architecture.md` | Features, crates, data flow, and budgets |
| `docs/design/benchmark.md` | The DSP kernels of M4, the benchmark image, and the decision rules |
| `docs/design/clock-and-status.md` | The switch to 320 MHz, the status message, and their emulator tests |
| `docs/design/device-access.md` | What may be done to the unit, and how |
| `docs/design/device-toolchain.md` | Toolchain pins, emulator checks, and their acceptance limits |
| `docs/design/engine.md` | The crate `vave-engine`: tracks, instruments, voices, inserts, mixer, and safety limiter |
| `docs/design/flash-gate.md` | The package, the programs that check and flash it, the attestation file, and the host tool |
| `docs/design/interface.md` | The screens, their levels and look, and what the keys, buttons, and knobs do |
| `docs/design/interface-code.md` | The crates `vave-ui`, `vave-demo`, and `vave-web`, the image `vave-prototype`, and the two pages |
| `docs/design/modulation.md` | Parameters, modulators, connections, and automation curves |
| `docs/design/ram-timing.md` | The timing program in download mode, its registers, its checks, and its run |
| `docs/design/project-format.md` | The stored project, its versions, its validation, and the project store of the crate `vave-project` |
| `docs/design/recovery-core.md` | The recovery core, its messages, and its emulator tests |
| `docs/design/roadmap.md` | Milestones and their order |
| `docs/design/sequencer.md` | The clock, clips, scenes, note effects, and tunings of the crate `vave-seq` |
| `docs/research/hardware.md` | The FM-1 as sources describe it |
| `docs/research/device-safety.md` | Update, backup, recovery, and known failures |
| `docs/research/rust-toolchain.md` | Compiler, board support, and emulator |
| `docs/research/prior-art.md` | Existing firmware, reusable code, and licences |
| `docs/research/feasibility.md` | What fits on the hardware, with the arithmetic |

## Workflow

1. Read the section of the design document that covers the change. A new crate gets its design document in `docs/design/` first.
2. Make the change in a worktree, and update the documents that it affects.
3. Run the checks below and fix what they report.
4. Commit in small commits. The subject is in the imperative mood, and the body says why.
5. Push the branch. Wait until the CI run for its last commit has succeeded in every job.
6. Fix every important review finding, and list the smaller ones in the report.
7. Run `just merge BRANCH` from the main checkout. It squash-merges the branch, removes its worktree and branch, and pushes `main`.

`just hooks-install` installs the git hooks once per clone.

## Validating Changes

| When | Command |
| --- | --- |
| Before every merge | `just check` |
| Before a merge that touches code that the device builds | `just check-device` |
| Once per clone, and after `scripts/device-pins.bash` or either `Cargo.lock` changes | `just toolchain-install`, which `just check-device` needs |
| The recovery core, its glue, the clock switch, the status message, or their scenarios | `just check-device-recovery`, `just check-device-recovery-block`, `just check-device-clock-code`. `just recovery-inputs` shows why the dependency hash changed. |
| Code of the sound engine, for an estimate of its cycles | `just device-cost` |
| The sound engine, to hear it | `just music DIRECTORY` |
| The costs with which the engine plans a block, or code that they describe | `just check-device-cost-table` |
| The RAM reader or its checks | `just check-device-ram-reader`, `just check-device-ram-reader-self-test` |
| The timing program or its checks | `just check-device-ram-timing`, `just check-device-ram-timing-self-test`, `just test-emulator-runner`. `just ram-timing-unexecuted LEVEL` prints what a review has to read. |
| The interface or its image | `just test-host`, `just check-device-prototype`. `just interface-screens DIRECTORY` draws the screens, `just emulator-page` shows the image in the browser, and `just interface-page` shows the page of the simulation. |
| Unsafe code, a crate, or a feature of the firmware, or the scripts that record a build | `just check-device-build-record`, `just check-device-flash-code`, `just check-device-self-test` |
| Code that the firmware runs, or the sizes of its stacks | `just check-device-stack-depth` |
| Code of the sound engine with large values on the stack | `just check-device-frame-sizes` |
| The package, its scripts, or its parser | `just check-device-package`, `just test-emulator-runner`, `just check-device-self-test` |
| Rust code, for everything that compiles on the host | `just check-host` |
| One part of it | `just check-host-clippy`, `just check-host-doc`, `just check-host-doctest`, `just test-host` |
| Rust code, for the checks that no target affects | `just check-rust` |
| Format Rust and TOML files | `just fmt` |
| The icons or characters of the interface | `just interface-shapes`, `just check-interface-shapes` |
| A Markdown file | `just check-prose <path>`, `just check-typos`, `just check-doc-references` |
| A manifest | `just check-deny`, `just check-unused-deps`, `just check-toml`, `just check-lint-tables` |
| The files in `assets/breaks/` | `just check-breaks` |
| The project store of `vave-project` | `just test-host-long`, which also runs the long tests of `vave-engine` and `vave-seq`, and `just test-host-store-search`, which takes hours |
| Cargo features | `just check-host-features` |
| `vave-unit`, for the Raspberry Pi 2 | `just unit-build`, which installs its pinned Rust release |
| A shell script or a recipe | `just check-shell` |
| A workflow | `just check-workflows`, `just check-workflow-pins` |
| The scripts of the flash gate | `just flash-gate-self-test`, `just check-shell` |
| `scripts/publish-page` | `just publish-page-self-test`, `just check-shell` |
| A checker | Its recipe that ends in `-self-test` |

`just check` and `just check-device` need network access for the advisory database. CI also runs `check-host-features`, `check-host-msrv`, `unit-build`, `test-host-long`, `coverage`, and `check-device`, which `just check` leaves out. Neither runs `test-host-store-search`.

## References

- [RFC2119] Bradner, S., "Key words for use in RFCs to Indicate Requirement Levels", BCP 14, RFC 2119, March 1997, <https://www.rfc-editor.org/info/rfc2119>.
- [RFC8174] Leiba, B., "Ambiguity of Uppercase vs Lowercase in RFC 2119 Key Words", BCP 14, RFC 8174, May 2017, <https://www.rfc-editor.org/info/rfc8174>.
