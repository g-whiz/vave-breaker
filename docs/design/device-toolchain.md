# Device Toolchain

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-25 |
| Applies to | The pinned compiler, the emulator checks, and the crates that they build |

## Abstract

Milestone M2 proves that a pinned community toolchain builds Rust images that boot in the emulator, play a correct tone, log, and compute the same DSP results as the host. This document specifies how the toolchain is pinned and installed, which crates the milestone adds, what the two checks accept, and how CI runs them. The milestone itself produces no package that can be flashed, and its checks prove nothing about the chip.

## 1. Introduction

The owner approved milestone M2 of `docs/design/roadmap.md` and decided on Rust with pinned versions of the community toolchain (OD-1 in Section 3 of `docs/design/architecture.md`). Everything else in this document is a proposal by the project's agents within that milestone, except where it cites an owner decision.

The facts and measurements behind the design are in `docs/research/rust-toolchain.md`. Its Section 2.4 holds this project's own measurements, which come from a trial on a computer, called the trial in this document, from a CI run, and from the images of this repository.

M2 builds raw images for the emulator only, and none of its recipes can find, open, or flash a unit. The recovery core (`docs/design/recovery-core.md`), the package, and the build gate come after M2 and before M4 (Section 3 of `docs/design/roadmap.md`). Section 4 of `docs/design/flash-gate.md` specifies the `.fwsc` package, which is the format that M-Flasher installs.

One third-party package does reach the disk. fm1-emu has the submodule `fm1-sid`, pinned by commit, and Cargo checks it out with the repository. The checkout lies in the ignored directory `.toolchain/` and contains the file `web/sidplayer.fwsc`. Its firmware is under GPL-3.0-only. No recipe builds the submodule or uses the package, and nobody flashes it.

## 2. Terminology

- pin: A version or git revision, with the SHA-256 of each downloaded archive.
- pin file: `scripts/device-pins.bash`, which holds the URL and the SHA-256 of the three archives: the Rust fork, the LLVM fork, and Cargo.
- raw image: The bytes of the application, with no package around them.
- runner: The host tool `tools/vave-emulator-runner`, which boots a raw image in the emulator (Section 5).
- tone image: The raw image of `vave-firmware`, which plays the test tone.
- DSP test image: The raw image of the binary `vave-dsp-check` (Section 4).
- marker: A fixed text in the log. One marker precedes the DSP results, and another tells the runner that they are complete.
- kernel: A small function that computes a fixed set of results for the DSP check.

Section 2 of `docs/design/architecture.md` defines portable crate and hardware crate.

## 3. Toolchain

### 3.1. Pins

The pin file pins the three archives. The `Cargo.toml` and `Cargo.lock` of the root workspace pin `fm1`, and those of the runner pin fm1-emu:

| Part | Pin | Use |
| --- | --- | --- |
| Rust fork | `pi32v2-1.100.1-2` | Compiler |
| LLVM fork | `pi32v2-23.1.8-3` | Linker, C compiler, archiver, and `llvm-objcopy` |
| Cargo | 1.100.1, the official archive | Builds the images, because the Rust fork contains no Cargo |
| `fm1` | Git revision `d498a7d` | Board support, linked into the images |
| fm1-emu | Git revision `c782d1e` | Emulator library for the runner |

Cargo is pinned because building `core` needs unstable flags, which another release may change. The runner is an ordinary host program, so the host's stable Rust builds it.

The pin file does not repeat the git revisions. The device recipes run Cargo with `--locked`, so Cargo stops when a manifest and its `Cargo.lock` disagree.

The two forks are the pair that fm1-rust documents as tested. The hashes are committed to the repository. A `SHA256SUMS` file fetched beside an archive is not trusted for this, because whoever replaces the archive can replace that file too.

`fm1` comes from git and not from crates.io. Version 0.2.7 on crates.io also played the tone in the trial, but it has an older audio interface and gives the application 240 KiB of RAM by default instead of 496 KiB.

The two `Cargo.lock` files, of the workspace and of the runner, pin all other crates. A change to a pin is a reviewed commit of its own (DEP-5 in `docs/rust-coding-standards.md`), because new compiler output can break code that has not changed. It also changes the dependency hash of the recovery core (Section 9.1 of `docs/design/device-access.md`).

### 3.2. Installation

The recipe `toolchain-install` installs the toolchain into `.toolchain/<key>/` in the main checkout, where the key is derived from the hashes of the three archives. Git ignores the directory. A worktree finds it through the common git directory, so all worktrees share one copy, and branches with different pins do not disturb each other. The two forks take about 725 MB, and Cargo, the archives, and the fetched crates come on top.

The recipe works in this order:

1. Download each archive into `.toolchain/downloads/`, unless it is already there.
2. Compare its SHA-256 with the pin file. Stop if a new download differs. Download a stored archive again if it differs.
3. Unpack the archives into a temporary directory, and check that the compiler, the linker, and Cargo start.
4. Rename the finished directory to its final name.
5. Fetch the crates and git repositories of the workspace, the runner, and the standard library into `.toolchain/cargo/`.
6. Create an empty ready file in `.toolchain/cargo/`. Its name is derived from the hashes of the three archives and from the contents of both `Cargo.lock` files.
7. Build the packager `fm1-cli` of fm1-rust, and move it to `.toolchain/<key>/packager-<revision>/`. Its revision is the one that `Cargo.lock` pins for `fm1`, and its own lock file pins its dependencies.

The recipe skips steps 1 to 4 when the toolchain is already installed, steps 5 and 6 when the ready file and the packager exist, and step 7 when the packager exists. A download fails when no connection forms within 30 s or when it stays below 1 KiB/s for 30 s, and the recipe retries it at most three times.

The other device recipes stop unless both the toolchain and the ready file exist. An interrupted installation therefore never looks complete, and `just toolchain-install` has to run again after either `Cargo.lock` changes. A lock lets only one installation run at a time, so running the recipe twice, or from two worktrees at once, is safe.

Nothing outside `.toolchain/` changes. The recipes pass the paths of the compiler and the linker to each command. The alternative, `rustup toolchain link`, was rejected because it changes the global Rust installation.

The other device recipes run Cargo offline. The one exception to working offline is `cargo-deny`, which `check-emulator-runner` runs and which fetches the advisory database.

### 3.3. Compiler Settings

| Setting | Value | Reason |
| --- | --- | --- |
| Machine verifier | Always on, through `-Cllvm-args=-verify-machineinstrs` | It finds some invalid machine code of a young backend. In the trial the image was the same with and without it. |
| `-machine-outliner-reruns` | Never used | LLVM 23.1.8-3 has a known miscompilation with it |
| Profile | `opt-level = "s"`, fat LTO, one codegen unit, `panic = "abort"` | Flash is limited, and these are the settings that the trial measured |
| Profile of `vave-dsp`, `vave-engine`, and `vave-mod` | `opt-level = 3` | The sound engine does not fit into the time of a block at `"s"` (Section 5.5 of `docs/design/benchmark.md`) |
| Warnings | Denied, including those of the linker | A linker message can hide a broken image |
| Settings from outside | Environment variables that start with `CARGO` or `RUST`, and Cargo configuration files outside `.toolchain/cargo/`, have no effect. A configuration file in that directory stops the build. | They would change an image, and the repository would not show it |
| `core` | Built from source for the target `pi32v2-none` of fm1-rust | The verifier then also checks `core` |

The compiler also has a built-in target, `pi32v2-unknown-none`, with a prebuilt `core`. It built faster and passed the same tests in the trial. It was rejected for now because the project's verifier flag does not check that `core`, and fm1-rust does not use this route.

The verifier itself crashes now and then while it builds `core` (Section 2.2 of `docs/research/rust-toolchain.md`). Such a crash fails the build. No recipe retries it silently, because a retry would also hide a real finding.

### 3.4. Raw Image

`just device-build IMAGE` links one image and extracts its raw bytes with `llvm-objcopy` into `target/device/IMAGE.bin`. The image is one of these:

| Image | Binary and feature |
| --- | --- |
| `vave-firmware` | The firmware with its default features, a release build |
| `vave-firmware-test` | The firmware with `recovery-test`, a test build |
| `vave-firmware-emulator` | The firmware with `emulator-log` |
| `vave-dsp-check` | The binary `vave-dsp-check` with `emulator-log` |
| `vave-prototype` | The binary `vave-prototype` with `emulator-prototype`, for the emulator only (`docs/design/interface-code.md`) |

The recipe also writes `target/device/IMAGE.record`, which lists the crates, the features, and the files with unsafe code of the image. For that, the compiler checks the code a second time after the build (Section 5.1 of `docs/design/flash-gate.md`).

The recipe links the program `vave-recovery-core` first and writes it to `target/device/vave-recovery-core.bin`. The build of the firmware embeds these bytes.

Builds in one worktree take a lock and run one at a time. The first three images come from the same binary name, so a second build could otherwise replace the binary before the first one has copied it.

The image tool `fm1-cli` of fm1-rust was rejected for raw images, because its command `fm1 package --app-only` also writes a `.fwsc` package, and only `just device-package` may make one. The flash gate uses it as the packager for that reason (Section 4.1 of `docs/design/flash-gate.md`). The bytes from `llvm-objcopy` equalled those from `fm1-cli` for both images of the trial.

## 4. Crates

| Crate | Kind | Content |
| --- | --- | --- |
| `vave-dsp` | Portable | The project's DSP code: the parameter ramp, the stereo gain, the functions `sine`, `exp2`, `tan`, and `log2`, and the components that `docs/design/benchmark.md` specifies. The tone uses `sine`, and the kernels run all of them. |
| `vave-kernels` | Portable | The kernels of Section 7, the full load, the cases, the statistics, and the records of the benchmark (`docs/design/benchmark.md`), and what an image and the runner must agree on about the log: `LOG_REGISTER`, `TONE_LINE`, `RESULTS_START`, and `RESULTS_END` |
| `vave-firmware` | Hardware | The firmware binary, which plays the tone in M2 and embeds the recovery core, and the second binary `vave-dsp-check`, which runs the kernels as target code and emits the results. A third binary, `vave-prototype`, runs the interface. |
| `vave-ram-timing` | Portable library, hardware program | The cases and results of the timing program, and the program `ram-timing` that runs in RAM in download mode (`docs/design/ram-timing.md`) |
| `tools/vave-emulator-runner` | Host tool | Section 5. It has its own workspace, which keeps the emulator's dependencies out of the firmware's lockfile. |

`docs/design/recovery-core.md` specifies `vave-recovery` and `vave-recovery-core`. `vave-hal` is not created in M2, because it would have one user. The other crates that access hardware are the recovery core, which must not share code with the firmware, and `vave-ram-timing`, which uses five registers and must not use `fm1`, because that crate takes over the whole chip. `vave-firmware` depends on `fm1` directly until `vave-hal` exists.

`vave-dsp-check` is in the package `vave-firmware` because all binaries write to the emulator's log through the same module. That module holds unsafe code, a volatile write to a register, and a second package would need a copy of it or a crate for it. The binary requires the feature `emulator-log`, so a default build leaves it out. The same feature brings in `vave-kernels`, on which the default build of `vave-firmware` does not depend.

The memory that the binary lends to the kernels is too large for the stack. It lies in a static of the crate `static_cell`, which lends it once and needs no unsafe code here. The feature brings in this crate too.

The kernels are in a crate of their own so that both sides compile the same source. Two copies could differ, and the check would then compare two programs.

The root `deny.toml` allows the git source of `fm1`, and allows MIT, Apache-2.0, and MPL-2.0 only for the crates that need them. The owner allows these licences for reuse (OD-3). Path dependencies between the project's crates name a version, because `deny.toml` bans wildcards.

The runner cannot inherit from the root workspace, so it has its own `deny.toml` and a copy of the lint tables in its `Cargo.toml`. `check-lint-tables`, which is part of `just check`, reports every lint that differs between the two workspaces. Nothing compares the settings that the two `deny.toml` files share.

## 5. Emulator Runner

The runner uses `fm1-soc`, the library of fm1-emu, with its just-in-time (JIT) compiler. It boots a raw image and captures the audio and the log. For the recovery scenarios it also acts as the USB host, presses keys, and lets the image run over resets (Section 11.1 of `docs/design/recovery-core.md`).

| Event | Result |
| --- | --- |
| The tone image has played the 44,886 frames that the check needs, about 1.02 s | The runner stops, and the check judges the capture |
| The DSP test image writes the end marker | The runner stops, and the check judges the capture |
| 10 s of emulated time pass first | Failure |
| The emulated CPU faults | Failure |
| Less than 1 KiB of a stack is still unused | Failure |

The tone image writes no marker, because it plays for as long as it runs. The time limit does not apply to the recovery scenarios, which have limits of their own.

The images have one stack for the main code and one for the interrupts directly below it (Section 7.1 of `docs/design/architecture.md`). They replace the two stacks of 8 KiB that the linker script of `fm1` sets [BSP-LD]. If the main code needs more than its stack, the next interrupt overwrites the variables of the function that runs. This gives wrong results without a fault, and only if an interrupt comes at the wrong moment, so an unrelated change to the code can hide or show it. A comparison of results is therefore no reliable test for it.

The linker script of `fm1` gives an image at most 585,440 bytes, or 884,448 bytes of the application area if the image sets the symbol `__fm1_assets_xip_end` [BSP-LD]. Only `vave-dsp-check` sets it. It holds every kernel, needs more than the first limit since the sound engine is built at `opt-level = 3`, and never leaves the emulator. Its file has 780,660 bytes with the kernels of the whole engine. The firmware images keep the first limit.

The runner accepts an image that keeps the stack pointers it found at power-on, or one whose stacks lie where `crates/vave-firmware/stacks.ld` puts them. It rejects every other place, because it cannot tell which bytes to check there. It checks the stacks in two ways:

- It fills both stacks with a pattern before an image starts. An image that has changed any of the last 1,024 bytes of a stack is rejected. The runner looks at these bytes each time it stops the image, which includes the moment before each reset.
- It compares the stack pointer with the same limit. In `just device-cost`, which runs `vave-dsp-check` one instruction at a time, it does this after every instruction. In all other runs it does this only when the emulator returns from the machine code that it compiled.

A frame that skips the last 1,024 bytes without a write to them is therefore certain to be found only by `just device-cost`, which `just check-device` does not run. The other runs may miss it. `vave-dsp-check` uses at most 4,800 bytes of the main stack (measured in the emulator). A function that builds a large value on its way into a static holds one or more copies on the stack, so it must not call the code that renders.

`just check-device-stack-depth` looks at the release build and the test build without running them. It follows every path through the code and through the recovery core in it, and adds up the frames of all functions that can be active at the same time. It fails in these cases:

- Less than 1,024 bytes of a stack would stay unused. On the stack of the interrupts, all interrupt entries count together, because interrupts of different priorities can nest. The check knows these entries by their return from an interrupt.
- The entry for exceptions, `vave_exception_entry`, is missing or uses the stack. It never returns, and the stack pointer may be the fault that it handles.
- A function can call itself, or does not leave the stack as it found it.
- A call or a jump leads to an address in a register that the check cannot find, and `scripts/stack-depth-code` does not list the call.

The largest sums are 2,908 bytes for the main stack and 712 bytes for that of the interrupts, both in the test build (calculated by the check). The emulator measured 2,908 and 636 bytes there. `vave-dsp-check` is not part of this check.

`just check-device-frame-sizes` looks at `vave-dsp-check` and fails if a function of `vave-dsp`, `vave-mod`, `vave-seq`, or `vave-engine` has a frame above 2,048 bytes, which is the limit of Section 11.1 of `docs/design/engine.md`. It follows the paths through each function as `just check-device-stack-depth` does, and a frame is the most that the function itself takes on one of them. A function that ends with a jump into another one also gets the frame of that one, if it is larger. The check does not see the functions of the engine that the compiler puts into those of a kernel.

The USB driver of `fm1` needs two parts of the chip that the emulator leaves out (Section 4 of `docs/research/rust-toolchain.md`). The runner puts them on the emulated bus, with the behaviour that the driver expects [BSP-COPY]:

- The memory-copy unit at `0x41300`. A copy is done at once and never fails.
- The CRC that the USB unit stores after received data. The runner adds it when the driver copies a receive buffer.

For the recovery scenarios the bus also imitates the waiting time and the faults of the bridge to the power domain, the access key, the write limit, and the core reset (Section 11.1 of `docs/design/recovery-core.md`).

For the clock switch, the runner also supplies the clock registers of the V15 bootloader and the expected ticks for its emulated clock, for the tone check and the silence check too (Sections 3.4 and 5.1 of `docs/design/clock-and-status.md`).

The alternative was the constructor of `fm1` that uses no memory-copy unit. It was rejected because the tests would then exercise a different USB path from the one that is flashed.

Two alternatives were rejected:

- The released `fm1-emu` program needs 15 to 18 s for each emulated second, prints only the first 20 log lines, and refuses a package without a boot area.
- The simulator of pi32v2-isa needs 72 s for the DSP results that the library computes in 0.04 s. It remains useful as an occasional second opinion.

`just device-cost` uses `vave-dsp-check` for an estimate. The runner steps through the image one instruction at a time, decodes each instruction with the table of pi32v2-isa in `fm1-isa`, and adds its cost and its waits. The words between the stages of a block show to which stage an instruction belongs. The output gives the stages of the slowest block of each kernel. The column `largest` holds the largest calibrated cost of each stage in any block, and their sum, because a stage can cost more in another block than in the slowest one. For both decoders of `vave-dsp`, it also gives the cost of each frame at two speeds, less that of the kernel `empty`. For each function of the project store, it gives the slowest call, the sum of all calls, and the stack below the caller. Section 5.5 of `docs/design/benchmark.md` holds the results. The estimate is not a check, so `just check-device` leaves it out.

The log goes through the debug-message register at `0x1EEE244`, which the emulator turns into text [EMU-SOC]. On the chip this register reports the cause of a fault [BSP-IRQ]. The code that writes it is therefore compiled only with the Cargo feature `emulator-log`, which is off by default. The images `vave-firmware-emulator`, `vave-dsp-check`, and `vave-prototype` turn it on, and `vave-firmware` does not. Logging over USB MIDI also worked in the trial and is the route for a real unit, but it needs an emulated USB connection.

The command `ram-reader` of the runner boots no image. It calls the RAM reader of `tools/ram-reader/`, the program that answers the command `FD61` in download mode, as the ROM does according to Section 10 of the specification of M-Bootloader [MBOOT-SPEC]. The runner supplies the three parameter words, the send function, and command blocks with the layout that M-Flasher uses [MF-USB]. Any access outside the memory that the program may use is a failure. `check-device-ram-reader` also disassembles the program and follows every path through it, because the runner sees only the paths that its commands take. These checks cannot show that the ROM of a unit keeps to that specification.

The commands `ram-timing`, `ram-timing-executed`, `ram-timing-report`, `ram-timing-estimate`, and `ram-timing-arguments` serve the timing program in the same way (Sections 7 to 9 of `docs/design/ram-timing.md`).

## 6. Tone Check

The tone image starts silent and then plays a 1,000 Hz sine with a peak of -40 dBFS on both channels. The check compares the log first. It then expects exactly 768 silent frames, about 17 ms. It fits a sine to all of the next 44,118 frames, about 1 s, by least squares and tests each channel. One LSB is one step of a 16-bit sample:

| Quantity | Expected | Limit |
| --- | --- | --- |
| Frequency | 1,000 Hz | Within 0.01 Hz |
| Peak level | -40 dBFS | Within 0.01 dB |
| Residual | 0 | At most 0.5 LSB RMS |
| Offset | 0 | Within 1.0 LSB |

The first three limits are those that the trial used. The offset limit is twice the -0.5 LSB that the trial measured. The trial measured a residual of 0.29 LSB, which is about the rounding error of 16-bit samples (calculated), so a limit of 0.5 LSB leaves little room for distortion.

The silent frames are the muted start that HW-8 in `docs/rust-coding-standards.md` requires. They are three blocks of 256 frames, in this order:

1. The two DMA buffers of `fm1`. At the pinned revision, `fm1` fills both with zeros and drives the data line of the converter low before it starts the output. It raises the line only once the output sends silence [BSP-AUDIO].
2. The first block that `vave-firmware` hands over, which is silent too.

A sound during these frames fails the check, and so does a tone that starts a block late.

The check assumes a sample rate of 44,117.647 Hz, which is 24 MHz / 544. The emulator's WAV files state 44,100 Hz. Read at that rate, a correct tone appears as 999.6 Hz and fails.

`check-device-tone` checks two images. `vave-firmware-emulator` must also log the expected line. `vave-firmware` must log nothing, and its bytes must not contain the address of the log register. The search skips the recovery core, which is the same in every image and uses two registers beside the log register.

`check-device-silence` checks `vave-firmware-test`. For as long as the tone check listens, the image must play only silent frames and log nothing. Its bytes must not contain the address of the log register.

The tests of the runner feed the check a wrong frequency, a wrong level, silence, an offset, a gap, a square wave, a sound before the tone, a late tone, and a recording that is too short. They pass only if the check rejects each one. `check-device-self-test` also runs the checks on images that they must reject, such as a truncated one.

## 7. DSP Comparison

The host and the target run the same kernels with the same inputs, and every result must match bit for bit. The check allows no tolerance, because a small tolerance would also accept a small code generation error. The trial showed that none is needed.

| Kernel | Covers |
| --- | --- |
| Ramp of `vave-dsp` | Existing project code, with a ramp of 65,535 steps |
| Biquad filter, 3 settings | Feedback in `f32` |
| `sine` of `vave-dsp` | Phase arithmetic and an `f32` polynomial |
| `exp2` of `vave-dsp` | Exponent arithmetic, an `f32` polynomial, and special values as inputs |
| Track of `vave-mod` | All modulators, curves, note values, and macros, with connections, lanes, and a jump in the song, over 300 control ticks |
| Song of `vave-seq` | 3,000 random edits, 1,600 calls of the history that edit, end steps, undo, and redo, tuned notes, and 400 blocks of the clock and of every lane, with swing and changes of tempo. Then 200 random splits of notes, and the events and the status of 600 blocks with random clips, scenes, commands, launches that are taken back, and live notes, of 96 blocks with a full song, and of 2 x 48 blocks in which the swing, the tempo, and the lanes change. |
| Project of `vave-project` | A project with full lists that is encoded, loaded, and encoded again, 20 copies with a wrong bit, and 80 with a wrong byte and corrected checksums |
| Project store of `vave-project` | A usual project and the largest one, each saved, checked, and loaded with a flash in RAM. Saves, deletions, and loads with a failing flash and damaged copies. |
| `tan` and `log2` of `vave-dsp` | Division, conversions through the bits of an `f32`, and special values |
| Empty kernel | The noise and the silence that every component gets as input |
| Each component of the sound engine | Blocks at full scale, of subnormal numbers, and of silence. The reverb runs for 100 blocks and gives one digest for each, because its moving diffusers reach the output late. Section 3.4 of `docs/design/benchmark.md` says how one joins. |
| Full load of the benchmark, the share of each core, and the modulation cases | A digest of each block, and a word after each stage of it |
| Saturating integer arithmetic | 16-bit and 32-bit edge cases |
| 64-bit integer arithmetic | Multiply, divide, shift, and multiply-accumulate among 16-bit and 32-bit loads |
| `f32` on raw bit patterns | Arithmetic, conversions, and software `f64` |
| Decay through subnormals | Results near zero |
| NaN results, and minimum and maximum of zeros | Special values |

There are two exceptions to the raw comparison:

- The kernels emit every NaN as the fixed pattern `0x7FC00000` on both sides, because the target returns `0x7F800001` where the host returns other patterns. A NaN on one side only is still a difference.
- The NaN kernel drops the sign of the minimum and the maximum of a positive and a negative zero, because Rust leaves that sign unspecified.

A test of the runner flips one bit in a result of each kernel in turn and passes only if the comparison rejects each one.

The chip can get a multiply with a 64-bit result wrong (Section 9 of `docs/research/hardware.md`), and the emulator cannot show that. `check-device-dsp` therefore also rejects the image if a function multiplies or divides 64-bit numbers. The functions of the compiler and the kernel for 64-bit arithmetic are exceptions. The check sees only code that a kernel uses.

## 8. Recipes and CI

`just check` stays limited to the host, so it needs no device toolchain. `just check-device` runs Clippy, rustdoc, `check-feature-docs`, `cargo-deny`, and the tests on the runner, builds the five images, runs the checks of Sections 6 and 7, of Section 11 of `docs/design/recovery-core.md`, of Section 5 of `docs/design/clock-and-status.md`, of the RAM reader (Section 5), of the timing program (Section 7 of `docs/design/ram-timing.md`), of the stacks (Section 5), of the interface (Section 4 of `docs/design/interface-code.md`), and of Section 4 of `docs/design/flash-gate.md` with their self-tests, and reports the image sizes. `AGENTS.md` says when it is required.

The CI job `device` does the following:

1. Restore the downloaded archives from a cache whose key is derived from the pin file.
2. Run `just toolchain-install`, which checks each archive against its committed hash before it unpacks it.
3. Run `just check-device`.
4. Write the size of each image to the job summary, because code size is a constraint (Section 7.2 of `docs/design/architecture.md`).

The cache holds only the archives. A cached copy of the unpacked toolchain would be used without a check against the hashes.

The other jobs do not depend on the device toolchain, so a fault in a community release cannot block them. The compiler needs glibc 2.39 or later, and Ubuntu 24.04 has exactly 2.39. Section 2.4 of `docs/research/rust-toolchain.md` reports a run of the job on GitHub Actions.

## 9. What the Checks Cannot Show

- Arithmetic on the chip. The emulator computes `f32` with the floating-point unit of the host. A match shows that the compiler generated correct code, and does not show that the chip computes the same result.
- The 64-bit multiply fault (Section 9 of `docs/research/hardware.md`). The compiler emits the instruction pattern, also at `opt-level = "s"` (Section 2.4 of `docs/research/rust-toolchain.md`), and no emulator reproduces the fault. `vave-firmware` contains no 64-bit multiply. Device code avoids 64-bit multiplies in audio paths until M4 has measured them. Audio code that needs one can put it in a function of its own that is never inlined. felucca-bsp reports that this form ran for 8 minutes at 360 MHz without a fault. The decoder that it tested then took 7.8 ms per frame instead of 5.1 ms, which is about 53% more time (calculated). The source calls this about 50% of the speed [BSP-CPU].
- Stack use that no scenario reaches. The checks of Section 5 see only the paths that an image takes in the emulator, and only the interrupts that come there. Outside `just device-cost`, they can also miss a frame that no code writes to. `just check-device-stack-depth` closes both gaps for the release build and the test build, and not for `vave-dsp-check` or for code on CPU1.
- A muted start on the unit. The evidence for it is the source of `fm1` and the recording from the emulator (Section 6).
- Speed. `just device-cost` gives an estimate from the costs that other projects and this one measured for single instructions, and only the unit shows the true cost.
- The clock. SAFE-13 of `docs/design/device-access.md` requires 320 MHz in firmware that is flashed. No call in fm1-rust that sets the CPU clock was found, so `vave-firmware` has code of its own for it, which `docs/design/clock-and-status.md` specifies. `vave-dsp-check` leaves the clock alone. The emulator runs at a fixed rate whatever the clock registers say, so its checks can show the register writes but not the clock of the chip.
- Parts that no image uses: CPU1, atomics between the cores, flash storage, the screen, and the controls apart from REC. The firmware scans the controls, but only for the battery count.
- What Section 11.4 of `docs/design/recovery-core.md` lists for the recovery core and USB.

A build that passes `check-device` therefore meets none of the conditions for flashing in Section 5 of `docs/design/device-access.md`.

## 10. Open Questions

1. How often does the open verifier crash occur in CI? It occurred neither in the CI run nor in the trial that Section 2.4 of `docs/research/rust-toolchain.md` reports.

## 11. Security Considerations

The device toolchain runs third-party code on development computers and in CI. The threats are a malicious or replaced release, and a compiler that produces wrong code. A compromised host or GitHub account is out of scope.

- The compiler, the LLVM fork, fm1-rust, and the emulator are young projects with few maintainers. Nobody here has audited them.
- A committed hash proves only that a download is unchanged since it was pinned. It does not prove that the release was honest or correct at that time.
- The hashes are checked when an archive is unpacked. Nothing checks the unpacked compiler, standard library, LLVM tools, Cargo, and packager in `.toolchain/` again after that. The flash gate compares the files of the crates with the pinned ones (Section 5.1 of `docs/design/flash-gate.md`).
- Build scripts and procedural macros run with the rights of the user. This project has read the build scripts of `fm1`, `fm1-audio`, `fm1-assets`, `wl82-hal`, `wl82-pac`, `rticx-pi32v2`, `fm1-core`, and `fm1-emu`, and the shell scripts of fm1-rust. Apart from one CI script of fm1-rust that downloads felucca-bsp, which this project does not run, they run only the pinned compiler tools, Cargo, and git. The build scripts of third-party crates and of `compiler_builtins`, and the dependencies of the packager, were not read.
- The build has no sandbox. A malicious build script can read what the user can read.
- The checkout of `fm1-sid` contains a third-party `.fwsc` package (Section 1). No tool stops M-Flasher from installing it. Section 6.1 of `docs/design/device-access.md` requires the owner's approval for any third-party package.
- `vave-firmware` links the unsafe code of `fm1` and has unsafe code of its own, for the write to the log register and for the glue of the recovery core (Section 14 of `docs/design/recovery-core.md`). `vave-kernels` is portable and holds none (OD-22).
- The firmware reads messages from the USB host (Section 14 of `docs/design/recovery-core.md`). In the emulator, the runner is that host. The runner boots only images that this repository builds. Its parser of packages treats the file as untrusted.

The remaining risk is a malicious pinned release or an unread build script. This design proposes to accept it, because upstream Rust does not support the chip. Reviewing each change of a pin limits when new code enters.

## 12. Operational Considerations

The Cargo features are `emulator-log` and `recovery-test` of `vave-firmware`, both off by default. Section 10 of `docs/design/recovery-core.md` describes `recovery-test`. The images build for `pi32v2-none`. `vave-kernels` also builds for the host, and so does `vave-firmware`, but only so that the host checks can compile it. The toolchain needs x86-64 Linux with glibc 2.39 or later, and a C linker for build scripts. The runner needs the host's stable Rust, and its checks need `cargo-nextest` and `cargo-deny`.

| Failure | Recovery |
| --- | --- |
| The toolchain is missing, or the pin file or either `Cargo.lock` has changed | Run `just toolchain-install` |
| A download stalls or fails | Run `just toolchain-install` again. It keeps the archives that are complete. |
| A manifest and its `Cargo.lock` disagree | Update the `Cargo.lock`, and run `just toolchain-install` |
| A checksum differs | Stop. Find out why the file changed before anyone edits the pin. |
| The verifier crashes | Report the failed build and compare it with the known upstream issue. A person or agent may start the build again and says so. |
| The runner reports a timeout or a CPU fault | Read the captured log. The build has failed. |
| The DSP comparison differs | Treat it as a compiler fault or a target-dependent kernel until the cause is known. Do not add a tolerance. |

## 13. References

All pages were read on 2026-12-22.

- [BSP-AUDIO] fm1-rust, `fm1/src/audio.rs`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [BSP-COPY] fm1-rust, `fm1/src/usb_midi/copied.rs`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [BSP-CPU] felucca-bsp, `docs/CPU.md`, main, <https://github.com/hugelton/felucca-bsp>.
- [BSP-IRQ] felucca-bsp, `chip/fm1_irq.h`, main, <https://github.com/hugelton/felucca-bsp>.
- [BSP-LD] fm1-rust, `fm1/runtime/fm1.ld`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [EMU-SOC] fm1-emu, `crates/fm1-soc/src/lib.rs`, at c782d1e, <https://github.com/joakimeriksson/fm1-emu>.
- [MBOOT-SPEC] M-Bootloader, `docs/SPEC.md`, main, <https://github.com/jvitkauskas/m-bootloader>.
- [MF-USB] M-Flasher 0.13.0 with the 32-bit fixes, `src/usb.rs` and `src/jl.rs`, <https://github.com/g-whiz/m-flasher>.

`docs/research/rust-toolchain.md` lists the sources on the compiler, fm1-rust, and the emulator.
