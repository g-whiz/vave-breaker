# Rust Toolchain for the FM-1

| Field | Value |
| --- | --- |
| Status | Living document |
| Date | 2026-12-22 |
| Applies to | The compiler, board support crates, and emulator that the firmware is built and tested with |

## Abstract

Rust runs on the FM-1 through a community fork of the Rust compiler and of LLVM. The compiler fork is about a month old, has very few maintainers, and its LLVM had a wrong-code fix on the day of this research. This project has built images with it that boot in the emulator and compute the same DSP results as the host, and has run nothing on an FM-1. This document records the state of the toolchain, what the board support crate fm1-rust covers, what the emulator can and cannot show, and which fallbacks exist if the compiler fails.

## 1. Scope

This document covers building and testing. `docs/research/prior-art.md` covers code to reuse. Section 1 of `docs/research/hardware.md` explains the evidence words and the confidence levels.

Upstream Rust and LLVM do not support the pi32v2 instruction set. This project has built test images with the fork and run them in software only. Section 2.4 holds all of its measurements, and every other statement comes from a source unless it says otherwise.

## 2. The Community Toolchain

### 2.1. State

| Item | Finding | Source | Confidence |
| --- | --- | --- | --- |
| Compiler | A fork of Rust 1.100.1, tier 3, `no_std`, described by its author as a proof of concept | [RUST-REL] | High |
| Compiler releases | 1.100.0-1 on 2026-11-22, 1.100.1-1 on 2026-12-17, 1.100.1-2 on 2026-12-20 | [RUST-REL] | High |
| LLVM releases | 23.1.5-2 on 2026-11-04 to 23.1.8-4 on 2026-12-22, often several a week | [LLVM-REL] | High |
| Maintainers | One listed for the compiler. fm1-rust has effectively one author too. | [TARGET-DOC] | Medium |
| Origin | Reverse engineered, and partly written with AI assistance. 1,085 of 1,171 instruction forms are confirmed on the chip. | [ISA] | High |
| Licences | Rust fork MIT or Apache-2.0, LLVM fork Apache-2.0 with LLVM exceptions | [RUST-REL] [LLVM-REL] | High |
| Host | x86-64 Linux with a glibc like that of Ubuntu 24.04. LLVM also has 64-bit ARM builds. | [RUST-REL] [LLVM-REL] | High |
| Integrity | Both projects publish `SHA256SUMS`, made by the same workflow as the files. The sums find a damaged download and not a compromised repository (inferred). | [RUST-REL] | High |

fm1-rust documents this pair as tested, with Cargo 1.100.1 ([RUST-BSP], code, High):

| Tool | Release |
| --- | --- |
| Rust fork | `pi32v2-1.100.1-2` |
| LLVM fork | `pi32v2-23.1.8-3` |

### 2.2. Wrong Code

- Issue 4 described firmware that hung at start although the compiler reported success. An LLVM bug and an ignored LLVM error caused it. It was closed on 2026-12-17, fixed in 1.100.1-1 [RUST-4].
- An LLVM change merged on 2026-12-19 fixed 21 bugs in the compiler, assembler, and linker [LLVM-13].
- LLVM 23.1.8-3 still has a miscompilation that appears only with the flag `-machine-outliner-reruns` [LLVM-FIX]. The flag must stay off.
- Issue 8 is open. The machine verifier crashes now and then while it builds `core`. The build then fails visibly [RUST-8].

The maintainer recommends the LLVM machine verifier for firmware CI, through `-Cllvm-args=-verify-machineinstrs` [RUST-4]. fm1-rust uses it in its own CI ([RUST-BSP], code, High).

### 2.3. Capabilities

| Item | Finding | Source | Confidence |
| --- | --- | --- | --- |
| `f32` | Hardware | [ISA-LLVM] | High |
| `f64` | Software | [ISA-LLVM] | High |
| Vectorization | None documented | [LLVM-README] | Medium |
| Atomics | Up to 32 bits. Read-modify-write masks interrupts and takes a lock that both cores share. | [ISA-LLVM] | Medium |
| Memory order between cores | Not established | [ISA-GAPS] | High |
| Inline assembly and interrupt functions | Work, as unstable features | [RUST-README] | High |
| Debug information | DWARF works. No hardware debugger was found. | Web research | Medium |
| C code | Links through the C ABI | [ISA-LLVM] | Medium |
| Speed for C code | 9.1% faster than the vendor's clang in the project's measurement on an SMK-37 Pro. About 4% slower in a third-party estimate. | [ISA-LLVM] [ISA-10] | Low |

No speed figure for a comparable Rust groovebox on the FM-1 was found.

The compiler also has a built-in target, `pi32v2-unknown-none` [TARGET-DOC], with a prebuilt `core`. fm1-rust uses its own target specification instead (Section 3).

### 2.4. Measurements by This Project

These measurements were made on 2026-12-22. No unit was involved, so there is no unit revision to name.

The CI run and the table of 64-bit multiplies at the end of this section concern code that arrived in the commit that added this section. Everything else comes from a trial on an x86-64 computer with Debian 13 and glibc 2.41, and the trial code is not in this repository.

The trial images were built with the pair of Section 2.1, Cargo 1.100.1, and fm1-rust at d498a7d. The settings were `opt-level = "s"`, fat link-time optimization, and the machine verifier. They ran in the emulator library of fm1-emu at c782d1e, at its default clock of 240 MHz.

| Item | Result |
| --- | --- |
| Compiler package | Runs, and needs glibc 2.39 or later. It contains no Cargo. |
| Size on disk | 496 MB for Rust and 229 MB for LLVM, unpacked |
| `tone` example of fm1-rust | Builds in 15.1 s from clean with the verifier, and 14.5 s without. The image is the same. |
| Tone image of this project | 2,456 bytes. It boots, logs a line, and plays. |
| Tone | 1,000.0000 Hz at a sample rate of 44,117.647 Hz, with a peak of -39.9988 dBFS. The target was 1,000 Hz at -40 dBFS. |
| Repeated builds | Three builds of the image, from different sources and directories, gave the same package |
| Raw images | For both trial images, the bytes from `llvm-objcopy` equal those from `fm1-cli` |
| Verifier crash of issue 8 | Not seen in about 16 device builds of the trial, or in the CI run |
| Built-in target with its prebuilt `core` | Builds in 1.4 s instead of 11 s, with the same DSP results |
| CI run | One run of the job `device` of this repository, on GitHub Actions with `ubuntu-latest`, for an earlier state of the change that added this section. It succeeded in 72 s without a cached archive. |

The DSP test compared 49,557 result words between the host and the target code. It covers the ramp of `vave-dsp`, a biquad filter, a sine polynomial, saturating and 64-bit integer arithmetic, `f32` and software `f64` arithmetic, and subnormals:

- Every numeric result matched bit for bit, at the optimization levels 0, 1, 2, 3, s, and z.
- Four raw NaN patterns differed. The target returned `0x7F800001` where the host returned `0xFFC00000` or kept the pattern of the input.
- The simulator of pi32v2-isa gave the same bytes as the emulator.

The match shows that the compiler generated correct code for these functions. It does not show what the chip computes, because the emulator uses the floating-point unit of the host, and the simulator is a software model too.

The compiler does not avoid the pattern of the 64-bit multiply fault (Section 9 of `docs/research/hardware.md`). In the DSP test of the trial at `opt-level = 3`, a 16-bit load stands four instructions before a 64-bit multiply-accumulate that uses its result. The tone image of the trial contains no 64-bit multiply.

The compiler emits the pattern at `opt-level = "s"` too, which was the setting of both images of this table. It counts the 64-bit multiplies in two images that this repository builds. The counts were made on 2026-12-22 from the disassembly of the images:

| Image | 64-bit multiplies | Within 8 instructions of a 16-bit load | Within 8 instructions of a 32-bit load |
| --- | --- | --- | --- |
| `vave-firmware` | 0 | 0 | 0 |
| `vave-dsp-check` | 12 | 2 | 7 |

The window of 8 instructions is this project's choice and comes from no source. Neither the emulator nor the simulator can show whether the fault occurs.

## 3. fm1-rust

fm1-rust is the community board support package. It is about a month old. Version 0.2.7 of its crate `fm1` is on crates.io, and `main` is 0.3.0-pre.

| Area | State | Hardware check claimed by the project |
| --- | --- | --- |
| Display, stereo audio output | Supported | Yes |
| Keys, encoders, LEDs, TRS MIDI input, battery | Supported | Not stated for all |
| USB MIDI, and logging over it | Supported | Partly |
| Stereo USB audio to the host | Supported | Yes, on one board revision |
| Multichannel USB audio | Not supported | - |
| Flash storage | Supported, by default two records of 3,584 bytes each | A read-only check. Writes were tested in emulation only. |
| Watchdog and reset cause | Supported | A diagnostic example exists |
| Entry into download mode | Supported by a function | Used by its examples |
| CPU1 | A probe, a persistent worker, and one audio example | Yes, for the examples |
| Lock between cores | Not found | - |
| FFT unit | Not found | - |

Other facts that shape the design:

- The board support package, its executor, and its critical sections run on CPU0 only. Its documentation advises keeping the DSP state on CPU1 [RTICX].
- The application and its assets must end below `0xDC000`, less the storage partition at the top of that range [RUST-BSP].
- Its target specification is `pi32v2-none.json`, and its build instructions compile `core` from source [RUST-BSP].
- The licence of the crate `fm1` is "MIT AND MPL-2.0 AND Apache-2.0" [RUST-CARGO].
- Its notes list unexplained stalls on the device [RUST-AGENTS], and USB DMA that writes past its buffer [RUST-DMA].

## 4. Emulators

fm1-emu runs complete firmware packages on a computer without a display. It is written in Rust under the MIT licence and has x86-64 and 64-bit ARM Linux builds [EMU]. These statements come from its source and documentation (code, High).

It can show:

- That a package boots, draws, answers USB MIDI, and produces audio, which it writes to a file.
- What a firmware does when CPU1 misreads RAM, with `--flaky-core1`.
- What a power cut during a save leaves in flash, with `FM1_FLASH_CUT`.
- An estimate of cycles in the strict mode of `fm1-live`, set by `FM1_STRICT=1`. That mode also faults on misaligned access.

It does not boot an app-only package, which is what `fm1 package --app-only` writes. `fm1-emu` stops with "no chip key or app area in the flash image", because the package has no boot area. This project saw the refusal and booted the raw image instead, placed at offset `0x120` of the flash window.

It cannot show:

- The device's speed in its default mode, which assumes 240 MHz and one instruction per cycle.
- The chip's own `f32` arithmetic, which it computes with the floating-point unit of the host.
- The 64-bit multiply fault of Section 9 of `docs/research/hardware.md`.
- Exact FFT results, which differ from the chip by 1 to 3 units in the last place.
- The core reset through bit 4 of register `0x10000`, which the update path and fm1-rust's entry into download mode use. The emulator ignores it. It does model the watchdog reset and the reset through the power register `PR_PWR`, with RAM kept.
- Download mode. No model of the mask ROM's download mode was found.
- The memory-copy unit at `0x41300`, which the USB driver of fm1-rust with the feature `usb-midi-copy` needs. Reads of its registers give 0.
- The CRC that the USB unit stores after received data, which the same driver checks.

No figure for the accuracy of the strict mode was found. The simulator in pi32v2-isa runs code without the rest of the device, which suits a comparison of DSP code between the host and the target [ISA]. It took 72 s for the DSP test of Section 2.4, and the emulator library took 0.04 s.

## 5. Vendor Toolchain

M-VAVE's SDK and most community firmware use C and JieLi's clang 4.0.1 [OPEN]. It runs on Windows and x86-64 Linux. No licence terms for the toolchain itself were found, and fm1-dock's script downloads it with no checksum (code, High).

## 6. Fallback Routes

| Rank | Route | Evidence | Main risk |
| --- | --- | --- | --- |
| 1 | Rust through the community fork | Runs on the FM-1 | Wrong code from a young backend |
| 2 | Rust core with some C, linked by the fork's linker | Documented | Edge cases of the ABI, licences of vendor libraries |
| 3 | Rust to C with mrustc, then a C compiler | No embedded use found | Untested |
| 4 | Rust to WebAssembly to C | Desktop use only | RAM use and speed |
| 5 | LLVM output of upstream Rust into the vendor's clang | An attempt failed | LLVM 23 against LLVM 4 |

The ranking is inferred. Portable `no_std` crates keep the routes open.

## 7. Conflicts Between Sources

| Topic | Conflict | Handling |
| --- | --- | --- |
| Issue 4 | One report called it open without reading it. GitHub shows it closed. | Closed on 2026-12-17 |
| fm1-tona as proof on hardware | One screenshot caption says that it runs live on an FM-1. All its figures come from an emulator. | Not used as a hardware proof |
| Features of fm1-rust | One report lists no USB audio and no flash writing. The repository has both. | The repository wins |
| Target name | `pi32v2-none` in fm1-rust, `pi32v2-unknown-none` in the compiler | Both exist. The first is a specification file of fm1-rust, and the second is built into the compiler. Follow fm1-rust when its crates are used (inferred). |
| Fix for the LLVM bug of issue 4 | LLVM 23.1.6-3 or 23.1.7-1 | Both are older than the tested pair |
| Speed against the vendor's clang | 9.1% faster or 4% slower | Open |

## 8. Open Questions

1. Does the chip compute the same DSP results as the host? The pinned pair does so in the emulator, for the functions that Section 2.4 lists.
2. Does the 64-bit multiply fault of Section 9 of `docs/research/hardware.md` occur in this project's code on the chip, and at which clock? The compiler does emit the pattern, also at the optimization level of this project's images (Section 2.4).
3. Are the atomics and the memory order between the cores sufficient for an audio mailbox without a lock?
4. How close is the strict mode of the emulator to the device?
5. What causes the stalls that fm1-rust reports, and do they affect this unit?

## 9. References

All pages were read on 2026-12-22. A date in an entry is the date of the source.

- [EMU] fm1-emu, master, <https://github.com/joakimeriksson/fm1-emu>.
- [ISA] pi32v2-isa, main, <https://github.com/jvitkauskas/pi32v2-isa>.
- [ISA-10] pi32v2-isa issue 10, 2026-12-21, <https://api.github.com/repos/jvitkauskas/pi32v2-isa/issues/10>.
- [ISA-GAPS] pi32v2-isa, `docs/GAPS.md`, main, <https://raw.githubusercontent.com/jvitkauskas/pi32v2-isa/main/docs/GAPS.md>.
- [ISA-LLVM] pi32v2-isa, `docs/LLVM.md`, main, written for LLVM 23.1.5, <https://raw.githubusercontent.com/jvitkauskas/pi32v2-isa/main/docs/LLVM.md>.
- [LLVM-13] pi32v2-llvm pull request 13, merged 2026-12-19, <https://api.github.com/repos/jvitkauskas/pi32v2-llvm/issues/13>.
- [LLVM-FIX] pi32v2-llvm commit e297f61, 2026-12-22, <https://api.github.com/repos/jvitkauskas/pi32v2-llvm/commits/e297f61>.
- [LLVM-README] pi32v2-llvm, `README-PI32V2.md`, <https://raw.githubusercontent.com/jvitkauskas/pi32v2-llvm/pi32v2/README-PI32V2.md>.
- [LLVM-REL] pi32v2-llvm releases, 2026-12-22, <https://github.com/jvitkauskas/pi32v2-llvm/releases>.
- [OPEN] M-VAVE, FM1 Open SDK, main, <https://github.com/m-vave/fm1_open>.
- [RTICX] fm1-rust, `fm1-rticx/README.md`, main, <https://raw.githubusercontent.com/fm1-rust/fm1-rust/main/fm1-rticx/README.md>.
- [RUST-4] pi32v2-rust issue 4, closed 2026-12-17, <https://github.com/jvitkauskas/pi32v2-rust/issues/4>.
- [RUST-8] pi32v2-rust issue 8, 2026-12-21, <https://github.com/jvitkauskas/pi32v2-rust/issues/8>.
- [RUST-AGENTS] fm1-rust, `AGENTS.md`, main, <https://raw.githubusercontent.com/fm1-rust/fm1-rust/main/AGENTS.md>.
- [RUST-BSP] fm1-rust, `fm1/README.md`, main at d498a7d, <https://raw.githubusercontent.com/fm1-rust/fm1-rust/main/fm1/README.md>.
- [RUST-CARGO] fm1-rust, `fm1/Cargo.toml`, main, <https://raw.githubusercontent.com/fm1-rust/fm1-rust/main/fm1/Cargo.toml>.
- [RUST-DMA] fm1-rust, USB DMA notes, main, <https://raw.githubusercontent.com/fm1-rust/fm1-rust/main/docs/usb-dma/README.md>.
- [RUST-README] pi32v2-rust, `README-PI32V2.md`, <https://raw.githubusercontent.com/jvitkauskas/pi32v2-rust/pi32v2/README-PI32V2.md>.
- [RUST-REL] pi32v2-rust releases, 2026-12-20, <https://api.github.com/repos/jvitkauskas/pi32v2-rust/releases>.
- [TARGET-DOC] pi32v2-rust, target documentation, <https://raw.githubusercontent.com/jvitkauskas/pi32v2-rust/pi32v2/src/doc/rustc/src/platform-support/pi32v2-unknown-none.md>.
