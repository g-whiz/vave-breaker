# Benchmark

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-25 |
| Applies to | Milestone M4: the first DSP code of `vave-dsp`, the benchmark image, and the decisions that its results settle |

## Abstract

The benchmark measures what the sound engine costs on both cores of the unit. Its kernels are the first reusable DSP code of the firmware, from an oscillator to a reverb. A silent image times them and sends the results over USB, so an agent collects them without a person. This document specifies the kernels with their tests, the image, the report, and the rule that turns each result into a decision.

## 1. Introduction

Everything here is a proposal, except where it cites an owner decision. Section 4 of `docs/design/roadmap.md` asks the questions. OD and PROP numbers refer to `docs/design/architecture.md`, SAFE numbers to `docs/design/device-access.md`, and RT and HW numbers to `docs/rust-coding-standards.md`. The firmware sets 320 MHz at start-up (`docs/design/clock-and-status.md`). `docs/design/flash-gate.md` describes the flash gate and the host tool `vave-unit`, which this design extends. The benchmark never writes flash. A smaller program that needs no flash write times single instructions and a few kernels earlier, in RAM and at the clock of the ROM (`docs/design/ram-timing.md`).

## 2. Terminology

- block (128 frames), control tick, insert: As in Section 2 of `docs/design/architecture.md`.
- kernel: A DSP component that the benchmark times. The functions of `vave-kernels`, which `docs/design/device-toolchain.md` also calls kernels, run these components.
- case: One kernel or load with one setting, core, cache state, and activity of the other core.
- timer tick: One count of TIMER4, which runs at 24 MHz. At 320 MHz it is 13.33 CPU cycles (calculated).

## 3. Kernels

### 3.1. Common Rules

- Audio and parameters are `f32` (PROP-7), because the chip adds and multiplies `f32` in about 2 cycles and divides in 3 to 4, and no CPU SIMD is documented (Section 2 of `docs/research/hardware.md`). Phases are `u32`, the decoder uses 32-bit integers, and delay memory holds 16-bit samples to save RAM. No kernel uses `f64` or a 64-bit multiply.
- A kernel processes slices of 1 to 128 frames in place, because control ticks and note events split a block. Inserts take one slice per stereo channel. Parameters are newtypes that refuse NaN and values out of range. The caller lends the delay memory.
- `core` has no `tan`, `exp2`, or `log2` for `f32`, so `vave-dsp` gets its own. Their relative error is at most 0.00001 for `exp2` and 0.0001 for `tan` up to 20 kHz, and the absolute error of `log2` at most 0.0001. `docs/design/modulation.md` plans the same `exp2`, and `vave-dsp` holds the only one. The distortion, the compressor, and the EQ turn decibels into a factor through its `decibels_to_gain`, and the reverb needs `exp2` for its decay time.

### 3.2. Algorithms

All kernels are written from the cited descriptions, and no code is copied. The state is a limit for one instance, without the memory that the caller lends. An interface marked "stereo" is `process(&mut self, left: &mut [f32], right: &mut [f32])`. Section 3.4 lists the parameters.

| Kernel | Algorithm | State | Interface |
| --- | --- | --- | --- |
| Oscillator | Saw and pulse with a two-sample polynomial correction at each step (PolyBLEP) [BLEP] [STMLIB] | 32 bytes | `render(&mut self, shape: Shape, output: &mut [f32])` |
| Filter | State-variable filter with trapezoidal integration, and low, band, and high outputs [SVF] | 72 bytes | Stereo |
| Distortion | Soft clip x - 4x^3/27 up to x = 1.5, and 1 beyond, with first-order antiderivative antialiasing [ADAA]. Below an input step of 0.01 it uses the curve at the midpoint. | 48 bytes | Stereo |
| Compressor | Feedforward, with a soft knee and smoothing in decibels [COMP]. The channels share one gain, computed every 8 frames and ramped. | 64 bytes | Stereo |
| EQ | Low shelf, two peaks, and high shelf, as biquads with the responses of [COOKBOOK]. They use sums of its coefficients, because the rounded coefficients miss the limit of Section 3.3 at 40 Hz. | 160 bytes | Stereo |
| Delay | 16-bit line at half the rate, with a half-band filter, interpolation from 8 points, and feedback | 128 bytes | Stereo, plus `line: &mut [i16]` |
| Reverb | Four all-pass diffusers into a recirculating tank [PLATE], 16-bit at half the rate | 256 bytes, and at most 32 KiB lent | As the delay |
| Decoder | 4-bit mono IMA ADPCM [IMA] in 256-byte blocks of 505 samples [RIFF], with linear interpolation | 32 bytes | `render(&mut self, data: &[u8], output: &mut [f32]) -> Result<(), DecodeError>` |
| FM pair | Phase modulation of one sine by another, with feedback, on a sine of its own with a polynomial of degree 5 [FM] | 48 bytes | `render(&mut self, output: &mut [f32])` |
| Noise | Linear congruential generator into the band-pass output of the filter, with a gain that keeps the level (Section 4.3 of `docs/design/engine.md`) | 96 bytes | `render(&mut self, output: &mut [f32])` |
| Drum models | `Kick`, `Snare`, `Metal`, and `Clap`, and the loops and oscillators of `Metal` (Section 4.3.1 of `docs/design/engine.md`) | 328 bytes, 12 for the oscillators, and 14,784 bytes lent for the loops | `render(&mut self, output: &mut [f32])`. `Metal` also takes the square waves. |
| Ring-down | Two critically damped decays for each channel, which start from the last 64 samples of a voice (Section 5.6 of `docs/design/engine.md`) | 48 bytes | `stop(&mut self, last: [&[f32; 32]; 2], gain: &StereoGain)`, and `add(&mut self, left: &mut [f32], right: &mut [f32])` |
| Envelope | A line to 1, then a constant factor per frame towards the sustain level or 0 (Section 6 of `docs/design/engine.md`) | 32 bytes | `process(&mut self, samples: &mut [f32])` |
| DC blocker | High-pass filter of the first order at 5 Hz (Section 8.2.4 of `docs/design/engine.md`) | 8 bytes | Stereo |
| Limiter | One gain for both channels, with an instant attack (Section 8.3 of `docs/design/engine.md`) | 8 bytes | Stereo |
| Modulation | `TrackModulation` of the crate `vave-mod` | `docs/design/modulation.md` | The same |

The filter computes its coefficients for groups of 8 frames, and only while a parameter moves. An output that does not change has a loop of its own, which leaves out the mix of the three outputs. `process_mono` filters one channel, so a voice pays for one channel only.

The FM pair rounds its phase shift to 1/2,097,152 of a turn, which moves the phase by at most 0.0000015 radians (calculated). Its sine has an error of at most 0.00007, where `sine` stays below 0.000001. The modulation multiplies this error, so the largest one comes at an index of 10. The table gives it relative to the tone, for modulators from 20 Hz up (measured on the host over 10 s for each pitch):

| Feedback | Root mean square | Largest sample | Limit of the test |
| --- | --- | --- | --- |
| 0 | -65 dB | 0.0007 | 0.0009 |
| 0.5 | -64 dB | 0.0013 | 0.0017 |
| 1 | -62 dB | 0.0081 | 0.0085 |

At a feedback of 1, the modulator also amplifies its own error. For modulators from 2.5 to 10 Hz, the root mean square is then -60 dB, and single samples are off by up to 0.018, which no test covers. Section 4.3.5 of `docs/design/engine.md` gives the reason for the shorter sine.

[PLATE] gives its delay lengths for 29,761 Hz. At 22.05 kHz they take 32.5 KiB (Section 4 of `docs/research/feasibility.md`), so the reverb shortens them by 2% to fit the 32 KiB of the architecture. It gives each delay and each output a loss for its length instead of four decay factors, because a short decay would otherwise not lower the first 150 ms.

This project calculated the half-band filter of the delay and the reverb. It is an elliptic low-pass filter of the ninth order with 60 dB of attenuation from 12,540 Hz. Its passband ripple and its edge are chosen so that all poles lie on the imaginary axis. The filter then splits into two chains of all-pass sections at the lower rate, and the coefficient of each section is the squared magnitude of a pair of poles. The weights of the interpolation come from a linear program that minimizes the largest error up to 8,000 Hz while no gain exceeds 0.01 dB.

Both lines hold samples in a logarithmic 16-bit format with 2,048 steps in each octave down to -84 dBFS, equal steps below, and a largest sample of 4. Linear 16-bit samples rounded towards 0, as [PLATE] recommends, made a quiet sound decay too fast: a sine at -40 dBFS took 5 s instead of 10 s (measured on the host). The format rounds to the nearest step above -84 dBFS, where the loss of each feedback path is larger than the rounding, and towards 0 below, so the sound still ends in exact silence.

Both effects compute several samples in one pass, step by step, because short loops keep their numbers in registers. A pass of the reverb has up to 64 samples of the line and one of the delay up to 24. Every place that a pass reads lies further back than its length. The feedback of the delay takes the echo that was read 3 samples earlier instead of reading the line a second time. At rest both are the same, and in a glide the feedback follows the delay time 0.14 ms late (calculated). In the reverb, the moving diffusers follow a line between points of the sine that are 32 samples apart, and new gains move in a line within each pass.

The delay line clips at 4 times the full scale, which is +12 dBFS. The output of the reverb is not limited. Full-scale noise at the longest decay gave a peak of 3.1 (measured on the host), so the caller has to scale the send or the output of the reverb.

The decoder reads one code byte with its two samples at a time, because decoding a whole ADPCM block at once would make one audio block cost more than the next (RT-6). It stores its place and the last three samples and has no buffer. A table of 4 KiB in flash gives the step and the next index for each code, so no code needs a branch or a multiplication. The decoder plays at up to 4 times the speed, so it reads at most 512 samples per audio block. A slice that starts inside an ADPCM block adds up to 504 samples to its first audio block, because an ADPCM block can only be decoded from its start.

A recording can end inside its last block. The type `Samples` holds checked data with the number of its samples, and `Decoder::render_samples` plays silence after the last one. Up to there it gives the same results as `render`. By the calibrated estimate, it costs about 120 cycles more per audio block than `render`, which takes about 9,000 for a drum hit and 24,000 for a break at four times the speed. From the last sample until at most one ADPCM block later, silencing the surplus costs up to about 2,000 cycles more per audio block.

`vave-dsp` also has a decoder for the 3-bit format of the breaks (Section 4.2.1 of `docs/design/engine.md`). The kernels `decoder-3-bit`, `decoder-3-bit-slow`, and `decoder-3-bit-end` check it in the emulator. The loads still play breaks with the 4-bit decoder. Section 5.5 estimates the difference.

WaveGraph's effects use Q23, and its sampler uses 64-byte blocks, so it is a model here and not a dependency. Its licence, and that of the STM32F modules of Mutable Instruments, would allow reuse (Section 2 of `docs/research/prior-art.md`). `audio-codec-algorithms` is a development dependency for the tests only, under Apache-2.0, one of its two licences. It reads the block format of [RIFF], but it limits a step index above 88 where the decoder returns an error.

### 3.3. Host Tests

The sample rate is 44,117.647 Hz, and references are computed in `f64`. The limits are targets of this project, and nobody loosens one without reporting it.

The test profile optimizes `vave-dsp`, because some tests run minutes of sound. Checks for overflow stay on, and the optimization does not change the results of `f32` arithmetic.

| Kernel | Acceptance limits |
| --- | --- |
| Oscillator | Saw near 1,000 Hz: harmonics up to 5 kHz within 0.5 dB of 1/n, and aliases below the fundamental by at least 60 dB up to 5 kHz and 50 dB up to 10 kHz (calculated from the sinc^2 response of the correction) |
| Filter | Within 0.1 dB of the analytic response above -60 dB, from 20 Hz to 18 kHz, for cutoffs of 100 Hz, 1 kHz, and 8 kHz and Q of 0.5, 2, and 20. For a 440 Hz sine and a cutoff that moves on every control tick, everything from 2 kHz up is at least 60 dB below the sine. |
| Distortion | A small signal keeps its level to 0.1 dB up to 1 kHz. Above, the antialiasing takes treble away: 0.6 dB at 5 kHz and 2.4 dB at 10 kHz, each to 0.1 dB. For a 1,245 Hz sine at 20 dB of drive, the aliases below 10 kHz have at least 10 dB less power than with the plain curve. |
| Compressor | Within 0.1 dB of the static curve of [COMP] for constant inputs from -60 to 0 dBFS, and attack and release times within 5%. The limit applies to the time constant. The gain follows in groups of 8 frames, which may add up to 7 frames (0.16 ms, calculated). |
| EQ | Within 0.1 dB of the analytic response from 20 Hz to 18 kHz, for bands from 40 Hz, Q up to 4, and gains of -18, 0, and 18 dB |
| Delay, reverb | An impulse returns from the delay at the set frame. A repeat at any time, also between two frames, loses at most 1 dB at 8 kHz. For a 1 kHz sine at -6, -26, and -40 dBFS, the level after 30 repeats at a feedback of 0.9 is within 5% of the set fall in decibels, and the decay time of the reverb is within 20% of the setting. After 60 s of noise at the longest decay, the output is finite and then falls to exactly 0. |
| Decoder | Equal to `audio-codec-algorithms`. At least 20 dB signal-to-noise ratio for an encoded 1 kHz sine at -6 dBFS. Truncated data and a step index above 88 return an error. |
| FM pair | Carrier and five sidebands within 0.1 dB of the Bessel functions for indices 0.5, 2, and 5, above -60 dB |
| Noise | Section 12.3 of `docs/design/engine.md` |
| Drum models | Section 12.4 of `docs/design/engine.md` |
| Ring-down | For full-scale tones that stop at any of 64 phases, relative to a full-scale sine. Click from 2 to 8 kHz: below -80 dB at 55 Hz, -72 dB at 130 Hz, and -67 dB at 200 Hz. Thump from 30 to 200 Hz: at most 2 dB above that of a hard cut for sines from 240 to 1,200 Hz and for triangles of 450 and 600 Hz, and at most 3 dB for noise above 7 kHz. Click from 500 Hz to 8 kHz of a sine of 262 Hz: below -23.1 dB, and at least 3 dB below that of a hard cut. Thump of tones with long straight flanks, for which the kernel is worse than a hard cut: FM at a ratio of 1 below -5.2 dB at 262 Hz with an index of 0.3, and below -4.5 and -3.7 dB at 300 and 350 Hz with 0.5, and triangles below -4.1 and -3.2 dB at 262 and 350 Hz. Peak: at most 1.2 times the amplitude of a sine, 1.45 times that of the FM tone of 300 Hz, and for sines and triangles from 262 Hz up that of the last 32 samples. Exact silence after 1,280 frames. |
| Envelope | Times within 1% or one frame, and the simulation in Section 12.1 of `docs/design/engine.md` |
| DC blocker | Within 0.01 dB of the analytic response from 20 Hz to 18 kHz. A tone of 30, 40, or 60 Hz loses at most 0.13 dB and moves by at most 9.6 degrees. The slice after a broken one is that of a new filter. |
| Limiter | No sample above the ceiling for random bits, NaN, infinities, and every power of two. For a sine from 40 Hz, the distortion is at most -36, -30, and -22 dB at 3, 6, and 12 dB above the ceiling. |
| Modulation | Section 9 of `docs/design/modulation.md` |
| Every kernel: stability | Output stays finite for 60 s of full-scale noise, while each parameter jumps at every control tick to a random value or to an end of its range. The filter covers 20 Hz to 20 kHz with Q up to 40, and is below -120 dBFS 20 s after the input stops. |
| Every kernel: no panic | Random valid parameters, silence, full scale, and subnormal input. Tests cannot prove this, so a reviewer also checks RT-4. |
| Every kernel: no allocation | The crate does not link `alloc`, so code that allocates does not build |
| Every kernel: same result | Any split of a 128-frame slice gives the same bits while no parameter changes. Each kernel joins `Kernel::ALL`, and `just check-device-dsp` compares the host with target code bit for bit |

The helpers in `crates/vave-dsp/tests/dsp/support/` measure what the table asks for, and a test of each helper passes only if the helper rejects a wrong kernel:

| Helper | Use |
| --- | --- |
| `spectrum::amplitude`, `spectrum::Spectrum` | The level of one sine, and the largest alias or the power in a band beside given frequencies |
| `response::Response` | The gain of a linear stereo kernel at any frequency, compared with a formula |
| `splits::assert_splits_change_nothing` | The same bits for any split |
| `stability::assert_stays_finite`, `stability::assert_falls_to` | 60 s of noise with jumping parameters, silence, subnormal input, and a square wave, and then the decay to a limit |
| `random::Random`, `range::assert_range` | Noise and parameters from a seed, and the range of a parameter type |

### 3.4. Parameters and New Kernels

Each kernel has a public module in `vave-dsp`, such as `vave_dsp::filter`, which holds its parameter types and the kernel. `Frequency` is shared and lies at the root of the crate. The API documentation of each type states its range. A kernel type exists only once it works, because an empty one would look finished.

The constructor `new` takes the parameters in the order of this table. A function `set` takes the same ones and keeps the state, so a change goes on from the current sound. Where a jump would click, the kernel ramps it (RT-8).

| Module | Type | Parameters of `new` and `set` |
| --- | --- | --- |
| `oscillator` | `Oscillator` | `Frequency`. The shape is an argument of `render`. |
| `filter` | `Filter` | `Output`, `Cutoff`, `Resonance` |
| `distortion` | `Distortion` | `Drive` |
| `compressor` | `Compressor` | `Threshold`, `Ratio`, `Knee`, `Attack`, `Release`, `Makeup` |
| `eq` | `Eq` | `Shelf` (low), `Peak`, `Peak`, `Shelf` (high) |
| `delay` | `Delay` | `Time`, `Feedback` |
| `reverb` | `Reverb` | `Decay` |
| `decoder` | `Decoder` | `Speed` |
| `three_bit` | `Decoder` | `Speed`, from `decoder` |
| `fm` | `FmPair` | `Frequency`, `Ratio`, `Index`, `Feedback` |
| `noise` | `Noise` | `Brightness`. Only `new` also takes a seed, as its first argument. |
| `drums::kick`, `drums::snare`, `drums::metal`, `drums::clap` | `Kick`, `Snare`, `Metal`, `Clap` | `Settings` of the module. Only `new` also takes a `Kind`, as its first argument, and a seed after it where the model has noise. |
| `envelope` | `Envelope` | `Attack`, `Decay`, `Sustain`, `Release` |
| `dc_blocker` | `DcBlocker` | None, and it has no `set` |
| `limiter` | `Limiter` | None, and it has no `set` |

`Oscillator` and `FmPair` also have a function `add`, which adds to the output instead of replacing it. `StereoGain`, at the root of the crate, sets the level and the pan of a signal in one pass and ramps both over one control tick. A voice can therefore stay in one channel until its last step and needs no buffer for each generator. `RingDown`, also at the root, ends the drum hits that give way to others (PROP-18 in Section 5 of `docs/design/architecture.md`). It has no parameters. `FadeOut` fades a voice that goes on sounding for 256 frames, as the engine plans for a replaced slice.

The delay and the reverb are sends, so they give only the delayed sound. Their caller clears the line before the first call and lends the same one to each call. The two channels share it. The delay time is limited to what the line holds. A line of the delay below 72 samples cannot hold the shortest time of 64 frames, so it gives silence. After the last sample, the decoder gives silence.

A new kernel of `vave-dsp` changes three files, whose names are the same as that of its module:

1. `crates/vave-dsp/src/<module>.rs` gets the kernel type.
2. `crates/vave-dsp/tests/dsp/<module>.rs` gets the acceptance tests of Section 3.3.
3. `crates/vave-kernels/src/dsp/<module>.rs` gets an entry in `KERNELS` for each setting, made with `Kernel::from_blocks`. It holds the name, a function that sets the kernel up and hands it to `drive`, and the number of results with their digest. This puts it into `Kernel::ALL`. Its parameters go through `black_box`, so the compiler cannot compute the result in advance. The failing test `every_kernel_emits_its_known_results` prints the last two values.

A new module also gets a line for its `KERNELS` in the list `GROUPS`, in `crates/vave-kernels/src/dsp.rs`. No other list names a kernel or holds their number.

`just test-host` and `just check-device-dsp` then cover the kernel without another edit.

A kernel with a state of its own, such as those of `vave-engine`, is made with `Kernel::from_state`. All kernels share the memory of their states, because only one of them runs at a time. The type of the state gets a line in the table `states!` of `crates/vave-kernels/src/memory.rs`, and `Memory::start` lends the kernel a new one with both delay lines empty. The state of a song, which holds a whole engine, has a place of its own. An image holds a constant for each state of the table, and each constant is as large as the largest state. With the song among them, the image did not fit into the flash. The memory is therefore as large as the largest state of the table, the state of a song, and the lines.

## 4. Benchmark Image

### 4.1. Build

The image is a test build of `vave-firmware` with a new Cargo feature `benchmark`, which turns on `recovery-test`. It keeps the recovery core, the status message, and the silent output (SAFE-20), and links no flash code. M4 therefore needs no audible build and no safety limiter.

The kernel list, statistics, and record format are portable code in `vave-kernels`, so the host computes the expected digests from the same source. `Kernel::blocks` gives a kernel that its caller runs block by block, so the image times the code that `just check-device-dsp` compares.

The caller lends 32 KiB of delay memory from a static, because the main stack is smaller than that and lies above that of the interrupts (Section 7.1 of `docs/design/architecture.md`). The state of the kernel lives only until the caller returns, so on CPU0 the caller does the work of the main loop between slices (Section 4.4). Hardware code goes into `crates/vave-firmware/src/benchmark/`.

The first bootstrap session did not wait for the benchmark. It used the recovery test build without it, because its results on the clock, the watchdog, and the RAM that is kept over a reset shape the benchmark (Section 4.9 of `docs/research/device-safety.md`). The benchmark needs a new session, because it changes files on the dependency list of the recovery core.

All of the following is merged as one change, so that later kernels need no further session:

- `main.rs` starts CPU1 and calls one function of the benchmark.
- `service.rs` sends the records from a buffer. The file of that buffer joins the list, because `scripts/recovery-hashes` refuses a listed file that uses an unlisted module.
- `image.ld` and `scripts/device-build` get the new images.
- The manifest of `vave-firmware` gets the feature `benchmark`, which turns on `cpu1-probe` of `fm1`. The dependency hash covers the features too.

None of these files names a single kernel. A new kernel changes only `vave-dsp` and `vave-kernels`, which are not on the list.

`docs/design/flash-gate.md` accepts two image names, and the names of the benchmark images have to be added there. A portable crate cannot place a function in RAM, because that attribute counts as unsafe code. The linker script is therefore to place the kernels in flash for one image and in RAM for a second.

### 4.2. CPU1

Starting CPU1 is not yet safe, and no image that starts it is flashed until the points below are settled. fm1-rust offers a start in its feature `cpu1-probe` [BSP-CPU1]. This project does not enable it and needs a start of its own.

A study tried the feature in a copy of the firmware. Its results are of four kinds. "Emulator" means run in the emulator with code on both cores, "read" means read in the source, "measured by others" means on another FM-1, and "inferred" means concluded from the rest. Nothing was tried on the unit.

| Finding | Kind |
| --- | --- |
| The feature puts its own code at the reset entry, ahead of the C start-up and so ahead of the recovery core. This code holds CPU1 and loops forever if the hold does not read back. | Read |
| No watchdog of this project runs at that point, so such a hang would need a person who switches the unit off and on. | Inferred |
| `start()` resets TIMER4, which the recovery core has started, and leaves it stopped. | Read, emulator |
| `start()` puts its own entry into exception vector 1, which both cores share. The glue later replaces it. | Read, emulator |
| A fault on CPU1 is then silent. CPU1 stops in the entry of the glue, CPU0 runs on for the 12 s of the test, and `healthy()` still answers yes. | Emulator |
| `stop()` puts the old vector back, which removes the exception entry of the glue. It loops forever if the hold does not read back. | Read |
| `start()` sets bit 3 of `0x10008` and then restores the old value. Section 5.2 of `docs/design/clock-and-status.md` does not allow this write yet. | Read |
| The run bit of CPU1 reads 0 while CPU1 runs, so the recovery core did not hold it. The core now decides by the hold bit (Section 8 of `docs/design/recovery-core.md`). | Measured by others, emulator |
| With that change, the `7D` message reaches the request for download mode while CPU1 is idle, overwrites the boot record, or keeps the hardware lock. | Emulator |
| If CPU0 hangs while CPU1 feeds the watchdog through P33, no reset came within the 30 s of the test. | Emulator |
| If CPU1 calls `recovery::report()` for the main loop and the audio path, and command `10` stops the main loop, no reset came within the 30 s of the test. | Emulator |
| If CPU1 overwrites the request at `0x01C7FD80` and all three holds are lost, the ROM would not see the request. | Emulator |
| These three are not all the ways in which CPU1 can defeat the recovery functions, because it can write to all RAM that CPU0 uses. | Inferred |
| CPU1 started in nine of nine boots, with a software reset between them. In two other runs, CPU1 was stopped and released again within a boot. All five recorded tries failed and ended in a watchdog reset. | Measured by others [ISA-APP4] |

The start of this project is to be adapted from `boot.rs` of fm1-rust. That file names no licence of its own. The `Cargo.toml` of the crate says `MIT AND MPL-2.0 AND Apache-2.0`, and its `LICENSE` file holds only the MIT licence, so the licence of the file is first clarified with its authors. These rules apply to it:

- It has no code ahead of the recovery core, no wait without a limit, and no `stop()`. A start that fails holds CPU1 with a limited number of attempts and goes on with one core.
- It neither resets nor stops TIMER4.
- The exception entry of the glue reads the number of its core. On CPU1 it stores a mark that CPU0 reads, and then stops. On CPU0 it does what it does today.
- CPU0 has a deadline for every job (Section 4.4). It reports audio progress only after it has checked itself that a job is finished.
- The worker polls with interrupts masked. It uses no P33 access, no atomic read-modify-write operation, and no critical section. The last two can take the hardware lock, and CPU0 could then wait for it.
- CPU1 never calls `recovery::report()`, and never writes the state of the recovery core, the boot record, or the request at `0x01C7FD80`.
- A hold that fails leaves a mark in the boot record and in the status answer. Today the host cannot see that a hold failed. The recovery core needs this change before the first image that starts CPU1.

The order at a start is:

1. The recovery core
2. The clock switch
3. `fail_start_if_told()`, in a test build
4. The start of CPU1, with a worker that only polls
5. `Board::from_reset()`, which sets TIMER4 up again and raises the supplies
6. The entry of exceptions
7. The first job, only if the field `supply_setup` of the board reports success

No source shows which resets stop CPU1. A CPU1 that runs on after a reset could overwrite RAM while the ROM or the next image uses it. Once an image that starts CPU1 has run, download mode is therefore entered only by switching the unit off and on with REC held, until a test on the unit has shown which resets stop CPU1.

It is unknown whether CPU1 starts under M-Bootloader 3.1 at 320 MHz, whether each core has its own caches, and whether the memory order between the cores suffices. If CPU1 does not start, the image runs the cases of CPU0 and reports the reason.

### 4.3. Measurement

The firmware plays blocks of 256 frames today, and the architecture proposes 128 (PROP-1). The benchmark measures 128 frames, and also 256 for comparison if that costs little.

Both cores can read TIMER4, so a case times single blocks with it and subtracts an empty case. It first runs 64 blocks without timing them, and then reports the smallest, median, and largest time of 1,024 blocks. The median is the smallest time that half of the blocks did not exceed. A timer tick is 0.7% of a kernel that takes 2,000 cycles (calculated). The service interrupt stays on, and a case of its own measures what it adds on CPU0.

TIMER4 is the base method. fm1-rust offers no cycle counter, but the core has one, with counters of stalls for fetches, reads, and writes (Section 8 of `docs/research/hardware.md`). They would show how much of a time is waiting for memory. They run only while bits 0 to 2 of `DBG_CON` are set, and nobody knows whether that is safe while the firmware runs, because the bits may arm fault exceptions. They are therefore proposed as an extra measurement, which needs a safety check of its own first. The timing program of `docs/design/ram-timing.md` sets the same bits, but in the ROM and not while the firmware runs. No fault followed there on this unit (Section 2.2 of `docs/research/hardware.md`).

| Axis | Values |
| --- | --- |
| Core, placement | CPU0 or CPU1, with the kernels in flash or in RAM |
| Input | Full scale, silence, and a decaying tail (RT-6) |
| Cache | Warm: the block before ran the same code. Cold: 64 KiB each of filler code and filler data ran in between, because fm1-rust has no public function that empties the caches. A control case with half the filler must give the same time, or 64 KiB is not enough. |
| Other core | Idle, full load (Section 5.1), or random reads of 64-byte lines from flash |

The list of cases is `vave_kernels::cases`, which the image and the host tool share. The number of a case is its place in the list of the commit, and record 0 names the commit. Not every combination has a case:

- The control case and the work of the other core run with noise only.
- Kernels of the full load and of the modulation make their own input, so they count as full scale.
- `load-cpu0` and `load-cpu1` are the shares of Section 5.1, and each has cases on its core only. The same holds for the shares `load-busy-cpu0` and `load-busy-cpu1` of the busy load.
- `load` beside the full load means that both cores share it. Its result is that of one core.
- The modulation, `load-busy`, and the kernels of single tracks have no case beside the full load, because they use the same memory.

Two more groups of cases settle what Section 2.1 of `docs/research/hardware.md` leaves open:

- One branch that repeats in a loop, with taken, alternating, and random patterns. Equal costs mean that the core predicts no branch. In RAM at 48 MHz the costs were equal (Section 2.2.2 of `docs/research/hardware.md`).
- Loads and stores to RAM on one core while the other core is idle, and while it does the same. The difference is what the cores cost each other.

One branch or load is far shorter than a timer tick, so these cases need TIMER4 over many repetitions, or the counters.

### 4.4. Time Limits

The recovery core feeds the watchdog only if the main loop, the audio path, and the USB poll each report every 2 s. CPU0 therefore works in slices of at most 100 ms and runs the work of the main loop after each, which also refills the silent output. It waits at most 100 ms for CPU1 and then counts a failed job. The host sends the keep-alive message every 60 s, because a test build enters download mode after 300 s without one. A long run makes a record every minute, so a reset loses little.

### 4.5. Report

The host asks for each record, so a slow host loses none. The commands have the form `F0 7D 56 42 cc F7`: `20` starts the timing run, `21` the exchange run, and `22` the multiply run. `23` asks for the next record, and `24` for the last one again. A record starts with `F0 7D 56 42 25`, ends with `F7`, and has 42 bytes, which fit into one USB transfer. Numbers are sent in groups of 7 bits, high group first:

| Field | Bytes | Content |
| --- | --- | --- |
| Version, sequence, case, mode | 1, 2, 2, 2 | The format is version 1. The mode holds the axes of Section 4.3. |
| Count, errors | 3, 3 | Blocks or slices done, and errors |
| Smallest, median, largest | 5, 5, 5 | Timer ticks |
| Digest, check | 5, 3 | Hash of the output, and CRC-16 of the fields before it, with polynomial `0x1021` and start value `0xFFFF` |

The mode has one group of bits for each axis, from the lowest bit up. All other bits are 0:

| Bits | Axis | Values from 0 |
| --- | --- | --- |
| 0 | Core | CPU0, CPU1 |
| 1 | Placement | Flash, RAM |
| 2 and 3 | Input | Full scale, silence, decaying tail |
| 4 and 5 | Cache | Warm, cold, cold with half the filler |
| 6 and 7 | Other core | Idle, full load, reads from flash |

In record 0, the number of cases, 32 bits of the commit, and the measured clock in units of 0.1 MHz take the place of the times, and the other fields are 0. Case 16,383 means that no record is ready. `vave_kernels::record` writes and reads the messages. `vave-unit` is to get a command `benchmark` that starts a run, sends the keep-alive messages, checks sequence and CRC, compares the digests with the host's, and writes one comma-separated line per record. The change that adds the messages also adds them to Section 6.2 of `docs/design/device-access.md`, for test builds only. A research document holds the results as cycles, with the unit revision, commit, clock, and method.

## 5. Decisions

### 5.1. Full Load

The full load renders 4 tracks. It adds the modulation of their voices, a distortion, a compressor, and an EQ on each track, both sends, and an EQ and two compressors as the master chain. One of these compressors stands in for the limiter. It runs with a cold cache, flash reads, and all notes starting in one control tick.

`vave_kernels::load` holds this load. The modulation gives every parameter that it reaches a target on each control tick. Some targets, such as those from a step pattern, often repeat, and their ramps then rest. In a trial with an earlier load, the full load took 3% more when the ramps of all voices moved. Amplitude envelopes, note effects, and the sequencer are missing.

A track plays a break, 4 drum hits of different pitches (OD-50), or 4 synthesizer voices of 2 oscillators and a filter. The number of synthesizer voices is an assumption, because it is open. At most one track can play breaks (OD-49) and at most two can play drums (OD-52). A break needs the 2 voices of OD-10 only while a slice replaces another one, which fades out over 2 blocks and reads no parameters. The modulation therefore computes one voice for it.

The slowest load consists of 2 drum tracks, 1 break track, and 1 synthesizer track. By the estimate of Section 5.5, a drum track costs the most, and a break track costs 23 to 30 thousand cycles less than a synthesizer track. The load still has a break track, because only this one also reads much sample data from flash, which the estimate leaves out. If the reads of 8 to 12 thousand cycles in Section 5.5 are all that they add, a second synthesizer track in its place would raise the slowest load by 1 to 2%. This holds for the hand-made voices. Section 5.6 has the sums for the real ones. All of that falls on CPU0, so Section 5.5 gives rows of their own for this case and judges each core by the larger value. A clearly different ranking after a change to the kernels changes the load.

This load stacks worst cases that rarely meet in music:

- Both drum tracks play 4 hits in every block.
- The break plays at 3.8 to 4 times the speed of its recording. Each slice starts at sample 504, the last one of an ADPCM block, so the decoder reads that whole block at once. The slice before it fades out at the same speed.
- All notes start again together every 4 blocks, which is 11.6 ms.
- Each hit that starts takes the place of one that still sounds, so 8 hits stop in one control tick and end in the ring-downs of their kits (PROP-18 in Section 5 of `docs/design/architecture.md`).

A second load, the busy load, uses conditions that music can produce. The kernel is `load-busy`:

| Condition | Busy load | Reason |
| --- | --- | --- |
| Tracks | One with breaks, one with drums, and two synthesizers | A project that uses each instrument, with a bass and a lead or chords |
| Speed of the breaks | 0.8 to 1.0 | A break that was recorded near the tempo of the project plays near its original speed. |
| Start of the breaks | Sample 0 | A break that plays from its beginning starts at the first sample of its first ADPCM block. |
| Drum hits | 4, of which 2 replace others | A kick, a snare, and two cymbals ring at the same time. A sound that repeats while it still rings replaces itself, as a cymbal often does. |
| Start of the notes | Together every 4 blocks | All tracks can start a note on the same step. The interval is shorter than in music, but it does not change the cost of the slowest block. |
| Synthesizers, modulation, and effects | All in use | A project can use everything that a track offers for as long as it plays. |

The busy load shows how far the slowest load lies above ordinary use. It does not decide anything unless the owner changes the rule.

The kernels `load-track-breaks`, `load-track-drums`, and `load-track-synthesizer` render one track of each kind as the slowest load plays it.

The proposed split gives two tracks to CPU0, which are the break track and a synthesizer track. CPU1 renders the other two tracks and then runs the sends and the master chain, once all tracks are ready. The tracks share no state, so the result does not depend on the split.

The rules use the largest time of the slowest load, because the slowest block decides. A block has about 928,000 cycles at 320 MHz, and the 80% of PROP-5 are 742,400 (calculated). Rendering on CPU0 may use 40% of a block, which is 371,200 cycles. This is an assumption, because nobody has measured the interface, USB, and the sequencer.

### 5.2. Rules

| Question of the roadmap | Measured by | Rule |
| --- | --- | --- |
| 1. Kernel cost | Timing run | A kernel that is more than 10% faster in RAM is a candidate for the 64 KiB of RAM code, best gain per byte first. |
| 2. Tracks | Full load | 4 tracks with 3 inserts fit if CPU1 alone stays within 742,400 cycles, or if a fixed split keeps CPU1 within 742,400 and CPU0 within 371,200. 4 tracks are also the maximum (OD-4). If they do not fit, Section 5.3 applies. |
| 3. Two cores | Exchange run: 60 minutes of numbered jobs with check words, and compared digests | No error: PROP-4 stands. Errors that every check word catches: the owner decides. A wrong digest, a fault, or a failed start: CPU0 renders alone, within 371,200 cycles and with fewer voices (PROP-6). A test at 360 MHz needs the owner's approval (SAFE-13), a changed clock switch, and therefore a new bootstrap session. |
| 4. Flash reads | Reads of constants of the image, in order and at random, while the other core runs code from flash | The decoder reads flash directly if the full load fits that way. Otherwise a RAM buffer is filled one ADPCM block ahead, and the load is measured again. |
| 5. FFT | A driver of this project, because fm1-rust has none, from the registers in Section 3 of `docs/research/hardware.md`, on CPU0, with a wait of at most 1 ms | At most 5% of a block (46,400 cycles): the test for time-stretch goes ahead (PROP-11). Slower: spectrum display only. A result that differs from a software FFT by more than its rounding: unused. |
| 6. Image size | `just device-size`, and the size of each kernel in the linked file | The kernels are compared with the 528 KiB for code. The rest of the firmware is missing, so CI goes on reporting the size. |
| 7. 64-bit multiplies | Multiply run: 60 minutes each, inlined beside 16-bit loads, inlined beside 32-bit loads, and not inlined, checked with 16-bit parts. A reset counts as an error. | An error in an inlined form: a check of the linked image refuses it. No error: audio code still uses only the form that is not inlined, because a test proves no absence. An error in that form: no 64-bit multiply in device code. |
| 8. Modulation | `TrackModulation` with several counts of each item, to fit a cost per item | Section 5.4 |

### 5.3. Order of Cuts

By the estimate of Section 5.5, the slowest load is over the limits of both cores at `"s"`, and within them after step 1. With `opt-level = 3` for the sound engine, which is the setting of the firmware, it is within them without a step, but the work of the other core takes more than what is left on CPU0 if CPU0 renders 2 synthesizer tracks. The busy load is within them without a step at both levels. This does not show that any of them fits. The estimate leaves out cache misses, the work of the other core, and more. Only the benchmark image at 320 MHz can show that a load fits.

Depth of sound design comes first (OD-5). If 4 tracks do not fit, the full load is measured again after each step:

1. A control tick of 64 frames instead of 32 (PROP-2), which removes no feature. The owner has already allowed it for this case (OD-51), so it needs no further question. It waits for a measurement on the unit, and the estimate of Section 5.5 is not enough for it.
2. At most 1 drum track instead of 2. The owner has already accepted this too (OD-52), so it needs no further question.
3. Synthesizer voices, from 4 per track to 3 and then to 2. The owner put voices first.
4. Anything else is the owner's decision. No agent removes an insert slot.

### 5.4. Modulation

Section 6 of `docs/design/modulation.md` gives the counted instructions of each item, which are not measured cycles. With its 13 voices, the slowest load has 52 modulators, 272 connections, 419 targets and lanes, and 16 common phases per control tick, and 4 control ticks per block. With the measured average costs m, c, t, and p and the cost e of an empty track, a block takes 4 x (52m + 272c + 419t + 16p + 4e) cycles. A slot whose parameters move costs more than m, because `vave-mod` then computes its settings again, and no case has such a slot. Cases of their own time each modulator type and an exponential target.

One more case times the first control tick after a change to modules, slots, or connections, which also prepares the targets and connections. It reports the largest time for a track with all 35 targets and 8 lanes active, and `docs/design/modulation.md` gets the result.

A scene can change the clips of all 4 tracks (OD-37, OD-38) in one tick, which prepares the lanes of all tracks at once. This change stays in one tick, because the clips have to start together. A case of its own times the whole block with 8 new lanes and segments on each track, for both rows of this table:

| Voices | Change | Counted instructions per block | Estimated cycles per block (Section 5.5) | Part of a block |
| --- | --- | --- | --- | --- |
| 13, as in the slowest load | None | 78,829 | 184,000 | 20% |
| 13, as in the slowest load | New clips | 112,605 | 282,000 | 30% |
| 4 on each of 4 tracks | None | 86,278 | 201,000 | 22% |
| 4 on each of 4 tracks | New clips | 120,054 | 299,000 | 32% |

The estimates are calibrated values of the kernels `mod-load`, `mod-load-scene`, `mod-dense`, and `mod-dense-scene` at `opt-level = "s"`. They leave out the start of notes in that tick. At `opt-level = 3`, the four estimates are 11 to 24% lower.

The kernel `mod-patch` loads a whole patch on one track and starts 4 notes in every block. A block of it takes 203,000 cycles by the calibrated estimate at `"s"` and 114,000 at 3. Without the change and the notes, the same track takes 50,000 and 44,000. The load therefore adds 70,000 to 152,000 cycles. In a trial with a module in every place and 8 new segments, a reviewer of this project found 77,000 to 169,000. The upper figure is 18% of a block at `"s"`, which is why the firmware loads one track per block (Section 9 of `docs/design/engine.md`).

An earlier version of this rule allowed the modulation 225,000 cycles, which is 1 cycle for each instruction. The sources show that this is too low, so the rule now judges the modulation only as a part of the full load:

- If the full load fits, 4 slots (OD-55) and 32 connections (OD-43) per track stand, and `docs/design/modulation.md` gets the measured costs.
- Otherwise Section 5.3 applies. Fewer slots come after fewer voices, and the owner decides on them.

### 5.5. Estimate Before the Measurement

`just device-cost` runs both loads of Section 5.1 in the emulator, one instruction at a time, and weights each instruction with its cost from Section 2.1 of `docs/research/hardware.md`. The low and the high value use the lower and the higher figure of the sources, and both include the waits for a result. An `f32` instruction that is paired with a load or a store costs what the longer of the two costs. These are estimates from executed instructions and not measured cycles.

A third value is calibrated. It uses what single instructions cost on the unit (Section 2.2 of `docs/research/hardware.md`), and the figure of pi32v2-isa for an instruction that the unit has not timed. Compared with the low value, it takes 9 cycles for a taken forward branch, 6 for a backward one, 2 for a load or a store, and no wait for a loaded value. Nothing in it is fitted to a kernel. The second version of the timing program ran the single kernels and both loads on the unit. The calibrated value differs from the measured one by this much (calculated):

| Code | At `"s"` | At 3 |
| --- | --- | --- |
| Oscillator | +1% | +1% |
| Filter | -2% | +5% |
| EQ | -1% | +1% |
| Drum hit | 0% | -1% |
| Modulation of 8 voices on one track | -4% | -4% |
| Full load, slowest block | -1.2% | -1.2% |
| Full load, mean block | -1.4% | -1.4% |
| Busy load, mean block | -1.8% | -1.6% |

- Loads: the error lies between -0.7% and -2.1% for the slowest, the median, and the mean block of the full load, the busy load, and the three single tracks. The estimate is always too low.
- Single kernels: the error lies between -4% and +5%.
- Parts of a load, in the mean block: the modulation is 4 to 7% too low and the distortion 5 to 6%. All other parts lie between -2% and +3%. The sum is better than its parts because their errors partly cancel.

These errors hold for the kernels of commit `a9cd1b7`, in RAM at 48 MHz, on one core and without a cache. The present kernels differ from those in three ways: a ring-down takes the place of the fade of the drum hits, the busy load has 2 hits that replace others, and the break track plays one slice that replaces another instead of 2 that start at once. Other code can lie outside the range. The errors say nothing about the costs that the estimate leaves out (see below). The low value is also below the measured one for both loads, and the high value is 13 to 14% above it. The runs show no interrupts, so the errors are those of the model.

One cost of the model is known to be wrong and stays: a load, followed by an instruction that does not use its value, takes half a cycle less on the unit than the calibrated value says. A trial with this cost corrected made the case for it exact, and every load worse:

| Measured value divided by the calibrated one | At `"s"` | In the trial | At 3 | In the trial |
| --- | --- | --- | --- | --- |
| Full load, slowest block | 1.012 | 1.019 | 1.013 | 1.024 |
| Full load, mean block | 1.014 | 1.020 | 1.014 | 1.025 |
| Busy load, mean block | 1.019 | 1.024 | 1.016 | 1.027 |
| Modulation of 8 voices on one track | 1.04 | 1.04 | 1.04 | 1.05 |
| Filter | 1.02 | 1.02 | 0.95 | 0.97 |
| EQ | 1.01 | 1.01 | 0.99 | 1.02 |

The measurement covers one address and one pair of instructions, so it does not show when the half cycle is saved.

The calibrated value is the main figure of this section. A case is within the limits by the estimate if the calibrated value plus 3% stays below the limit of each core. The 3% are the largest error of a load, rounded up. They cover only the error of the model for a whole load, in RAM at 48 MHz on one core. The error for the part of each core was not measured. Cache misses, the work of the other core, flash reads, envelopes, and note effects are not in the 3%, and all of them together have to fit into the cycles that are left. No row below shows that a load fits. Only the benchmark image at 320 MHz can show that.

The high value takes 10 cycles for each conditional branch that is taken. The low value takes 7.5 for a forward branch and 6.3 for a backward one, which is what regular loops on an FM-1 pay for each pass [MATRYOSHKA]. A regular loop is therefore not nearly free. The unit gave 6 cycles for each pass of the shortest loop. A branch that changes its direction irregularly costs no more than a regular one (Section 2.2.2 of `docs/research/hardware.md`).

The tables show the slowest block of each load in thousands of cycles, with the whole image at `opt-level = "s"`, and with `opt-level = 3` for the sound engine. The profile of the firmware uses the second setting, as the end of this section explains. CPU1 may use 742, CPU0 371, and both together 1,114. "Left" is the limit less the calibrated value plus 3%, so a negative number is over the limit. "Other core" is what the work of the other core adds, at 0.1 cycle for each instruction [MATRYOSHKA-EMU]. The instructions are counted by `just device-cost`:

| Case at `"s"` | Both cores | CPU1 | CPU0 | Left on CPU1 | Other core, on CPU1 | Left on CPU0 | Other core, on CPU0 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Slowest load | 1,082 | 724 | 364 | -3 | 35 | -4 | 17 |
| The same with 2 synthesizer tracks on CPU0 | 1,111 | 723 | 395 | -2 | 36 | -36 | 18 |
| With a control tick of 64 frames (OD-51) | 971 | 659 | 316 | 64 | 33 | 45 | 15 |
| The same with 2 synthesizer tracks on CPU0 | 992 | 659 | 337 | 64 | 33 | 24 | 15 |
| With a synthesizer track in place of a drum track (OD-52) | 1,033 | 675 | 365 | 47 | 33 | -5 | 17 |
| The same with 2 synthesizer tracks on CPU0 | 1,063 | 675 | 395 | 47 | 33 | -36 | 18 |
| With both | 923 | 613 | 316 | 111 | 30 | 45 | 15 |
| The same with 2 synthesizer tracks on CPU0 | 944 | 613 | 337 | 111 | 30 | 24 | 15 |
| Busy load | 997 | 670 | 334 | 52 | 32 | 27 | 15 |

| Case at 3 | Both cores | CPU1 | CPU0 | Left on CPU1 | Other core, on CPU1 | Left on CPU0 | Other core, on CPU0 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Slowest load | 941 | 620 | 327 | 104 | 34 | 35 | 17 |
| The same with 2 synthesizer tracks on CPU0 | 960 | 618 | 349 | 107 | 35 | 12 | 18 |
| With a control tick of 64 frames (OD-51) | 844 | 565 | 283 | 161 | 32 | 80 | 15 |
| The same with 2 synthesizer tracks on CPU0 | 858 | 565 | 297 | 161 | 32 | 65 | 15 |
| With a synthesizer track in place of a drum track (OD-52) | 891 | 571 | 326 | 154 | 32 | 35 | 17 |
| The same with 2 synthesizer tracks on CPU0 | 914 | 571 | 349 | 154 | 32 | 12 | 18 |
| With both | 797 | 517 | 283 | 209 | 29 | 80 | 15 |
| The same with 2 synthesizer tracks on CPU0 | 812 | 517 | 297 | 209 | 29 | 65 | 15 |
| Busy load | 862 | 572 | 298 | 154 | 31 | 65 | 15 |

The first and the last row of both tables come from the present image. The other rows come from earlier builds, less what the shorter sine of the FM pair now saves in their drum hits. That is 10 at `"s"` and 16 at 3 with two drum tracks, and half of it with one (calculated).

The rows with 2 synthesizer tracks on CPU0 come from a trial in which a synthesizer track takes the place of the break track. The conclusions use the larger value for each core.

These cases keep no cycles on CPU0, by the calibrated value plus 3% and the work of the other core:

- At `"s"`: the slowest load and OD-52 alone, which are over the limit. The slowest load is also over the limit of CPU1 with the 3%.
- At 3: the slowest load and OD-52 alone, if CPU0 renders 2 synthesizer tracks. What is left there is about 6 thousand less than the work of the other core takes. With the break track, 18 thousand are left.

All other cases keep cycles on both cores. CPU0 is the tight one: 9 thousand are left with OD-51 and 12 in the busy load at `"s"`, and 50 and 49 at 3. At 3, 68 to 103 cache misses use this up at 720 or 480 cycles each (calculated). A block of the busy load runs 587 lines on CPU1 at 3, and the cache holds 512.

The rows with OD-51 and OD-52 are calculated from the parts and not from a build, and so are their instructions. A longer control tick halves the modulation, which saves 110 at `"s"` and 94 at 3. It also sets the parameters of the voices and effects half as often, which the rows do not count. The other track saves 53 and 54.

Step 3 of Section 5.3 follows after step 2. Half of the voices of the 2 synthesizers that are then left save 70 at `"s"` and 62 at 3, and also their part of the modulation (calculated).

The low and the high value of the slowest load are 1,094 to 1,246 at `"s"` and 946 to 1,076 at 3. Those of the busy load are 1,007 to 1,150 and 865 to 985. A block of the slowest load in which no note starts takes at least 1,007 at `"s"` and 879 at 3 by the calibrated value.

These figures also move when only the code around the loads changes. While `vave-engine` grew up to the mixer, the slowest load took between 1,089 and 1,094 at `"s"`, and it computed the same bits. Most of the difference lies in the drum hits. The cause is probably that the compiler inlines other functions once they have a second caller (inferred). A difference of up to 0.5% between two versions therefore says nothing about a kernel.

A stage can cost more in another block than in the slowest one. If each stage took its largest value at once, the slowest load would take 1,084 at `"s"`, and the busy load 1,008 instead of 997. The part of CPU0 in the busy load would take 342 instead of 334. At 3, the busy load would take 871 instead of 862 and its part of CPU0 304 instead of 298. No block of the loads takes that much, because the stages need the most in different blocks.

One track costs this much, with its modulation, its three inserts, and its level and pan:

| Track in its slowest form | At `"s"` | At 3 |
| --- | --- | --- |
| 4 drum hits that replace 4 others | 246 | 221 |
| 4 synthesizer voices | 196 | 174 |
| A break slice that replaces another one | 167 | 151 |

The two slices read up to 16 lines of 64 bytes from flash in the block in which they start. If none of them is cached, these add 8 to 12 (calculated). A break track then still costs less than a synthesizer track.

The loads play breaks with the 4-bit decoder. The decoder for the 3-bit format of OD-64 costs this much by the calibrated value at `"s"`, in cycles per frame and voice, without the start of a slice. `just device-cost` prints these figures after the loads:

| Speed of the recording | 4 bits | 3 bits |
| --- | --- | --- |
| 0.6 | 52 | 56 |
| 3.9 | 140 | 154 |

With 3 bits, two slices in the slowest block, of which one starts, take about 6 thousand cycles more (calculated).

The loads play drum hits with a recording and a tone, and none with a drum model. The kernels `hit-*` time one hit of each model for an audio block, without its level and pan and without the kit. In the kernels with settings that move, a new hit starts in every fourth block, and `just device-cost` prints that block, because it is the slowest one. The other columns hold the blocks without a start. The calibrated values in thousands of cycles are:

| Kernel | At `"s"` | Settings that move in each tick, at `"s"` | At 3 | Settings that move, at 3 | Start, with settings that move, at 3 |
| --- | --- | --- | --- | --- | --- |
| The oscillators of a kit, for one width of the squares | 13.0 | - | 4.4 | - | - |
| `Kick`, 909 bass drum | 17.6 | 18.6 | 17.5 | 18.2 | 19.6 |
| `Snare`, 909 snare | 18.7 | 23.2 | 18.0 | 21.6 | 23.0 |
| `Metal`, 808 open hi-hat | 11.6 | 19.7 | 10.8 | 17.4 | 20.9 |
| `Metal`, 808 cymbal | 27.2 | 42.5 | 26.3 | 38.9 | 41.3 |
| `Metal`, 808 cowbell | - | 31.2 | - | 28.9 | 31.6 |
| `Clap`, 808 clap | 13.6 | 17.6 | 12.6 | 15.5 | 16.0 |

For comparison, one hit with a recording and a tone takes 27.5 at `"s"` and 26.3 at 3 in the busy load, with its level, its pan, and its part of the ring-down. Level and pan take 5.0 for a stereo signal, which is the upper limit for a hit. A kit renders the oscillators only while a hit of `Metal` sounds, once for the hi-hats and the cowbell and once for the cymbal.

The kernels `kit-*` time the kit of `vave-engine`. Four hits start in the same block and replace the four that sound, which is the slowest case. The start includes the choice of the voices in `note_on`. All settings that the table counts move in every tick. The kernels give these calibrated values in thousands of cycles, for one kit and its slowest block, without the modulation of the track:

| Kernel | Hits | Settings per hit that move in each tick | At `"s"` | At 3 |
| --- | --- | --- | --- | --- |
| `kit-models` | Cymbal and three snares | 8 | 224 | 168 |
| `kit-plain` | The same | 2 | 215 | 159 |
| `kit-recordings` | Four with a recording of 3 bits and a tone | 8 | 215 | 165 |
| `kit-recordings-4-bit` | Four with a recording of 4 bits and a tone | 8 | 205 | 157 |
| Hand-made hits of the loads | Four with a recording and a tone | - | 110 | 105 |

- The modulation of the track takes 28 at `"s"` and 25 at 3 with 8 settings per hit, and 14 and 13 with 2. Its modulators are LFOs that belong to the track. Modulators of a voice cost more. The loads count their own modulation.
- The kernels alone, with moving settings and with level and pan, add up to 144 at `"s"` and 128 at 3 for the cymbal and the three snares (calculated). The kit adds the reading and conversion of its settings, the starts, the ring-down, and the buffers.
- A cymbal and three snares take 3 more at 3 than four recordings of 3 bits with their tones. Four cymbals would take 232, by the trial of Section 4.3.5 of `docs/design/engine.md`. The recordings themselves are only a part of what their hits take, because each hit also has an FM pair, two envelopes, and the conversion of 8 settings.
- Section 4.3.5 of `docs/design/engine.md` holds the cost of each kind of hit.

Both kits run on CPU1. The slowest load has two kits and the busy load has one. This is what they leave there of the 742 thousand cycles that CPU1 may use, if the kits of the kernels take the place of the hand-made hits (calculated):

| Hits in each kit | Slowest load at `"s"` | Slowest load at 3 | Busy load at `"s"` | Busy load at 3 |
| --- | --- | --- | --- | --- |
| Hand-made, as in the loads | -3 | 105 | 52 | 154 |
| `kit-recordings-4-bit` | -199 | -2 | -45 | 101 |
| `kit-plain` | -219 | -6 | -55 | 99 |
| `kit-recordings` | -219 | -19 | -55 | 93 |
| `kit-models` | -238 | -24 | -65 | 90 |

- At 3, the busy load fits with every kit. The slowest load lacks less than the time of one hit with any of them, and the work of the other core takes 35 more.
- At `"s"`, neither load fits with any of these kits.
- These rows replace only the drum hits. Section 5.6 has the load with all real parts.
- For such extremes, the budget of Section 10.1 of `docs/design/engine.md` ends the voices that were triggered least recently (OD-94). A weight for each hit inside a kit was rejected (Section 4.3.5 there).

The loads keep their hand-made hits until the engine itself becomes the load.

Before OD-62, each replaced hit was computed for 2 more blocks while it faded out. The ring-down in its place saved this much with the loads of that time, in thousands of cycles:

| Load | With the fade, at `"s"` | Saving at `"s"` | With the fade, at 3 | Saving at 3 |
| --- | --- | --- | --- | --- |
| Slowest load | 1,283 | 192 (15%) | 1,141 | 187 (16%) |
| Busy load | 1,048 | 45 (4%) | 913 | 45 (5%) |

In a trial with an earlier load, which played 2 break voices that started at once, the slowest load took 207 less at `"s"` and 199 less at 3 when replaced hits stopped at once. With the ring-down, it took 183 and 180 less. On the unit, a full load without the fade took 212 and 206 less with the kernels of commit `a9cd1b7`. The two ring-downs together therefore cost about 24 and 19 in the slowest block (calculated).

The parts of both loads, in thousands of cycles:

| Part | Slowest load at `"s"` | Slowest load at 3 | Busy load at `"s"` | Busy load at 3 |
| --- | --- | --- | --- | --- |
| Drum hits, with the ring-down | 220 | 210 | 110 | 105 |
| Synthesizers | 70 | 62 | 140 | 123 |
| Breaks | 59 | 55 | 27 | 25 |
| Modulation, with the start of the notes and the end of the replaced hits | 220 | 188 | 207 | 182 |
| EQ of 4 tracks | 158 | 140 | The same | The same |
| Reverb, and the sum of both effects and the mix | 101 | 80 | The same | The same |
| Delay | 77 | 49 | The same | The same |
| Distortion of 4 tracks | 57 | 50 | The same | The same |
| Compressor of 4 tracks | 42 | 35 | The same | The same |
| Master chain | 41 | 35 | The same | The same |
| Level and pan of 4 tracks | 20 | 20 | The same | The same |
| Sum of the tracks and the sends | 17 | 17 | The same | The same |

Three trials with an earlier load, in which 2 break voices started at once, show cases that cost more than those of the loads. They have only the low and the high value, and each figure is for one block:

| Case | At `"s"` | At 3 |
| --- | --- | --- |
| Modulation of the slowest load, when the parameters of every slot move | 255 to 295 | 212 to 247 |
| Reverb while its decay moves | 120 to 138 | 91 to 105 |
| Distortion of 4 tracks for a quiet passage, in which every step of the driven input is below 0.01 | 83 to 93 | 54 to 63 |

The estimate leaves out these costs, which come on top:

| Cost | Size |
| --- | --- |
| Instruction cache | A block of either load runs code from 486 to 487 lines of 64 bytes at `"s"` and 597 to 600 at 3, which is about 32 and 38 KB. If none of it is cached, the misses add 233 to 351 thousand cycles at `"s"` and 287 to 432 at 3 (calculated). This takes 480 cycles for a line, as measured for sequential code, or the 720 that the model of [MATRYOSHKA-EMU] fitted. |
| Flash reads of samples | Unknown. The estimate charges a load from flash like one from RAM. |
| Both cores at work | The model of [MATRYOSHKA-EMU] charges 0.1 cycle more for each instruction. For the slowest load, that is 51 to 52 thousand cycles for both cores together, which is about 5% (calculated). |
| Sequencer | 29,600 instructions in the median block while 4 clips play, and 287,000 in the most expensive block known (Section 12 of `docs/design/sequencer.md`). Its cost in cycles is not estimated. |
| Amplitude envelopes | 12 to 20 cycles per frame for each voice at `"s"`, or 1,500 to 2,600 per block, by the calibrated value. This includes one call of `set` for each tick of 32 frames with unchanged parameters. Times that change in every tick add about 3 (estimated). A release costs the least and an attack the most. A block in which a note takes over from a level above 1 costs 23. |
| Real synthesizer voices | The voices of the loads are hand-made. They have no amplitude envelope, no glide, no mix of the two oscillators, and no gains for the level and the pan of a note. With those of `vave-engine`, a synthesizer track costs up to 52 more at 3, by the kernel `synthesizer` (Section 4.4 of `docs/design/engine.md`). At `"s"`, the slowest load would rise to 1,135 to 1,155, which is over the 1,114 of both cores, and the busy one to 1,103 to 1,142 (inferred). Section 5.6 has the load of the real parts at 3. The hand-made loads stay as they are until the engine itself becomes the load. |
| Real channels and mixer | The channels, the sum, the calls of both effects, and the limiter of the loads are hand-made. Their levels and sends rest, they find no peaks, and they have no DC blocker. With those of `vave-engine`, the slowest load rises by at most about 66 at `"s"` and 55 at 3, if all levels, pans, sends, mutes, throws, and settings of the effects move at once (calculated, Section 8.2.3 of `docs/design/engine.md`). This comes on top of the row above. The busy load rises by at most as much. |
| Changes of inserts | Section 8.1 of `docs/design/engine.md` |
| Safety limiter | 34 cycles per frame at `"s"`, or 4,300 per block, by the calibrated value. The low and the high value are 35 and 43. A NaN in every frame raises the calibrated value to 68. |
| Note effects | Unknown |

The instruction cache has 512 lines (32 KB). If both cores share it, the lines of both count, and the code of a block fits at `"s"` and not at 3, where some of it is read from flash again in each block. If each core has a cache of its own, CPU0 needs 347 lines and CPU1 587 at 3. How much stays in the cache also depends on the number of ways, on which the sources disagree (Section 10 of `docs/research/hardware.md`), and on the other code that runs.

At `"s"`, jumps and the registers that they save take 22% of the slowest load, and a block makes 2,700 calls. With `opt-level = 3`, a block makes 1,100 calls, jumps fall to 18%, and the load falls by 13%. The results stay the same bit for bit. With the same setting for `vave-kernels`, which here stands in for the engine, the low estimate falls by another 3%, and the code of `vave-dsp-check` grows by another 25 KB.

Level 3 does not pay equally everywhere. Trials set the level for parts of the code. They ran an earlier load with the older kit, whose replaced hits faded out, and with 2 break voices that started at once:

| Code at 3 | Both cores | CPU1 | CPU0 | Lines of a block | Bytes of `vave-dsp-check` |
| --- | --- | --- | --- | --- | --- |
| None | 1,292 | 918 | 380 | 460 | 303,668 |
| Only `vave-mod` | 1,268 | 904 | 370 | 487 | 325,172 |
| Only `vave-dsp` | 1,173 | 825 | 354 | 544 | 318,448 |
| Only `vave-dsp`, without the EQ and the filter | 1,196 | 836 | 366 | 515 | 311,376 |
| Both, without the EQ and the filter | 1,175 | 825 | 356 | 537 | 332,100 |
| Both, without the EQ, the filter, and the reverb | 1,200 | 850 | 356 | 515 | 328,500 |
| Both | 1,153 | 814 | 345 | 568 | 339,104 |

- Little gain for much code: the EQ, which runs 72% more lines for 11% less time, the reverb without its converters, and the filter.
- No gain: the FM pair, which costs 4% more and keeps its size.
- Good gain for little code: the conversion to and from half the sample rate, the delay, the decoder, the gains, and the distortion.
- The modulation gains 14% and takes most of the growth of the image.

The best mix by these figures is level 3 for `vave-dsp` without the EQ and the filter. It keeps about 70% of the gain with 22% of the growth of the image, and a block runs 515 lines instead of 568.

On the unit, level 3 took 10% off the slowest block of the full load and 13% off that of the busy load, in RAM and without a cache (Section 2.2.2 of `docs/research/hardware.md`). The estimate gives 11 and 13% for the kernels of that run, and 13 to 14% for the present ones. The drum hit alone, with a compressed sample and a tone of 2 oscillators, got 4% slower.

A profile sets the level for each package, so the EQ and the filter would need a crate of their own. The attribute that sets it for a function is unstable, and marking the functions for size made the slowest load slower than at `"s"`, probably because the compiler no longer inlined small functions into them.

The profile of the firmware sets `opt-level = 3` for `vave-dsp`, `vave-mod`, and `vave-engine`, and `"s"` for the rest. With the voices of the engine, the slowest load does not fit into both cores at `"s"`, and no saving in single kernels came close to the difference. The setting has these effects (calibrated estimates in thousands of cycles, and sizes from the linked images):

| Item | All at `"s"` | Engine at 3 |
| --- | --- | --- |
| Slowest load | 1,082 | 941 |
| Kernel `synthesizer`, stage of the synthesizer | 142 | 116 |
| `vave-dsp-check` | 722,404 bytes | 813,504 bytes |
| `vave-firmware`, which holds only the test tone | 18,588 bytes | 18,588 bytes |
| Program of `docs/design/ram-timing.md` | 274,764 bytes | 307,764 bytes |

- Recovery core: its bytes and the core hash stay the same. The dependency hash changes, because it covers the profile. The change came before the first bootstrap session, so it cost no extra session.
- Stack: the largest depths of the release build and the test build stay the same.
- 64-bit multiplies: at 3, the compiler turns a division by a constant into a multiplication with a result of 64 bits, which can fail on the chip (Section 9 of `docs/research/hardware.md`). `just check-device-dsp` found this in the delay and in the decoders. They now hide the divisor or do without the division, and new code has to do the same. Division by a power of 2 is not affected.
- Flash: at 3, `vave-dsp-check` exceeds the first limit of the linker script of `fm1`, so it uses the whole application area (Section 5 of `docs/design/device-toolchain.md`). The static memory of its kernels starts empty, because one that held a kernel would take 158 KB more of the flash.
- Cache: whether the larger code costs more in the cache than it saves is still open, and only the unit can show it. If it does, the best mix above is the next to measure.

### 5.6. Load From the Real Parts

The kernels `song-*` play four tracks on the engine of `vave-engine`, with the sequencer, the instruments, three inserts on each track, the channels, and the mixer. They take the place of a sum of separate kernels, which this section held before. The hand-made loads of Section 5.1 stay until the benchmark image exists, and this change is step 17 in Section 15 of `docs/design/engine.md`.

| Kernel | Tracks | Conditions |
| --- | --- | --- |
| `song-slowest` | 2 synthesizers, 2 kits | All voices are taken over in one block. All 8 modulators run, and 32 connections move parameters of the instrument, the inserts, and the channel. The mixer moves its levels and times in each block. The kits play a cymbal and three snares. Four cymbals would take 64 more in each kit (calculated from Section 5.5). |
| `song-busy` | 1 sampler, 2 synthesizers, 1 kit | Each instrument has a usual patch, with 2 to 8 connections. A second beat replaces the chop, both chords, and 2 of the 4 hits. The mixer rests. |
| `song-load` | As `song-busy` | As `song-busy`, and one synthesizer gets a whole patch in the block of the second beat |
| `song-drums` | 2 synthesizers, 2 kits | The usual patches of `song-busy`. The second beat replaces all chords and hits. |
| `song-*-cpu0` | The first two tracks | The share of CPU0 |
| `song-*-cpu1` | The other two tracks and the mixer | The share of CPU1. `song-load` has no kernels for the shares. |

The inserts of each track are a distortion, a filter, and a distortion. Each kernel plays 8 blocks after one that is not counted, because the first tick of a new patch costs more than any other. The sequencer runs outside the counted part. `just check-device-dsp` compares the digest of each kernel with the host.

The notes of `song-slowest` and `song-drums` are quiet, because a distortion then takes longer (Section 5.5). With loud notes, `song-slowest` takes 28 less. `song-busy` plays loud notes. With quiet ones it takes 29 more. Both differences were measured before the latest changes of the kits, the events, and the master.

These are the calibrated estimates of the slowest block at 3, in thousands of cycles:

| Part | `song-slowest` | `song-busy` |
| --- | --- | --- |
| Synthesizer tracks | 2 x 231 | 2 x 174 |
| Drum tracks | 2 x 262 | 228 |
| Break track | - | 107 |
| Sum of the tracks | 26 | 25 |
| Delay send | 57 | 55 |
| Reverb send | 90 | 81 |
| Master level, DC blocker, and safety limiter | 14 | 14 |
| Both cores | 1,171 | 856 |
| CPU0 | 462 | 280 |
| CPU1 | 709 | 576 |

The column `largest` of `just device-cost` gives about 1 more at most for each of these kernels and parts, so nearly every part needs the most in the slowest block. The low and the high value are 1,158 to 1,341 for `song-slowest` and 846 to 988 for `song-busy`.

With the same hits, the sum of separate kernels is 1,270 for the slowest load and 989 for the busy one with a usual patch. The difference has these causes:

- Both sums hold 28 for the EQ and the compressor of the master chain, which the engine does not have yet.
- Both sums take 57 for three hand-made inserts of a track, among them the EQ, which is the dearest one. The three real inserts take 46 with loud input and 50 with quiet input (Section 8.1 of `docs/design/engine.md`).
- Without the master chain and with the real inserts, the sum for the slowest load is 1,198, and the kernel would take 1,143 with loud notes (both calculated). The separate kernels are therefore a good guide, and 5% too high.
- The sum for the busy load takes the break track with every parameter moving, which is 167. With a usual patch, it takes 107.

#### Limits

CPU1 may use 742, CPU0 371, and both together 1,114. The columns "Left" include the 3% of Section 5.5 and leave out the work of the other core, which adds the last two columns:

| Load | CPU0 | CPU1 | Both | Left on CPU0 | Left on CPU1 | Other core, on CPU0 | Other core, on CPU1 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `song-busy` | 280 | 576 | 856 | 83 | 150 | 14 | 30 |
| `song-load`, with the load on CPU0 | 323 | 576 | 899 | 39 | 150 | 15 | 30 |
| `song-drums` | 362 | 665 | 1,027 | -1 | 58 | 18 | 35 |
| `song-slowest` | 462 | 709 | 1,171 | -104 | 13 | 23 | 37 |
| 4 synthesizers with the conditions of `song-slowest` (calculated) | 461 | 648 | 1,109 | -104 | 76 | - | - |
| `song-slowest` with a break track in place of one synthesizer (calculated) | 394 | 709 | 1,103 | -34 | 13 | - | - |
| `song-slowest` with a control tick of 64 frames, OD-51 (calculated) | 408 | 655 | 1,063 | -48 | 68 | - | - |

- `song-busy` fits on both cores by the estimate, also with the work of the other core. If the master chain gets its EQ and compressor, 91 of the 150 are left on CPU1 after the work of the other core. Three inserts that cost as much as the hand-made ones would take 22 more on each core.
- The load of a whole patch adds 43 to its block, which is the difference between `song-load` and `song-busy`. The value for CPU0 is calculated from it. The song still fits, also with the load on CPU1, where 106 are then left (calculated).
- `song-drums` is ordinary music, because two drum tracks are allowed. It fits on CPU1, also with the work of the other core. On CPU0, its two synthesizers are 1 over the limit, and 20 with the work of the other core. This holds for a block in which all voices are taken over at once. The budget of Section 10.1 of `docs/design/engine.md` has to end voices there.
- `song-slowest` does not fit. CPU0 lacks 104, and CPU1 has 13 left and with the work of the other core lacks 24. No division makes it fit, because both cores together lack 91. The longer control tick halves the modulation, which saves about 107, and CPU0 is still over its limit. The voices have to be cut, by step 3 of Section 5.3 or by the budget of Section 10.1 of `docs/design/engine.md`.
- A busy load in which every parameter moves has no kernel. It lies between the two.
- No song changes a module in a slot. A change of one insert adds about 18 for the length of a fade (Section 8.1 of `docs/design/engine.md`).

Cache misses, reads of samples from flash, the sequencer, and note effects are not in these figures (Section 5.5). A block runs code from 1,196 lines of 64 bytes in `song-slowest` and 1,204 in `song-busy`. That is twice what the cache of 512 lines holds. The hand-made load runs 597. If each line of `song-busy` missed once, this would add 578 to 867 thousand cycles (calculated), so the estimate does not show that the busy song fits. Only the unit can show it.

#### Division Between the Cores

CPU0 renders its two tracks first, and CPU1 its own two and then the mixer. The kits stay on CPU1, because CPU0 has half the cycles. These alternatives were rejected:

- CPU1 runs the last insert and the channel of the tracks of CPU0. This moves about 25 for each track (calculated). `song-slowest` then lacks 52 on CPU0 and 39 on CPU1, so it fits on neither. The insert needs the parameter values of all 4 ticks of the block, so CPU0 would have to hand them over together with the sound, and the rest of the track could not run on CPU1 before CPU0 has finished it.
- The sends run on CPU0. The reverb can start only after all tracks and their sum, so CPU0 would wait. A send that plays one block later would avoid the wait and add 2.9 ms to the effect.
- The voices of a track are divided. The cores would have to exchange data within each tick (Section 14.1 of `docs/design/engine.md`).

A later session on the unit measures how much CPU0 has left (Section 4 of `docs/design/roadmap.md`). The 371 are 40% of a block and an assumption. With 44% (408), `song-busy` leaves 120 on CPU0, and `song-slowest` still lacks 67.

## 6. What Each Level Shows

| Level | Shows | Does not show |
| --- | --- | --- |
| Host | Section 3.3, the statistics, and the record format | Target code |
| Emulator | Equal digests, all commands and records, slices within the limits, silence, no flash write, and recovery during a run | Speed, caches, misread RAM, the multiply fault, and exact FFT results. Its times are never reported as results (RT-10), and the figures of Section 5.5 are estimates. The runner can run a program on CPU1, but it still rejects an image that starts CPU1. |
| Unit | Times, both cores under load, flash speed, and the arithmetic of the chip | Other units |

## 7. Parts for Parallel Work

Part A is merged first. It fixes the interfaces and gives each kernel its own source and test file, so parts B to F edit no `lib.rs`, no list of kernels, no manifest, and no file on the dependency list. Its hooks of Section 4.1 are a separate change that follows the first bootstrap session, and parts B to F do not wait for it. Parts B to K run side by side.

| Part | Content | Files |
| --- | --- | --- |
| A | Parameters, `tan`, `log2`, test helpers, kernel list, records, and the hooks of Section 4.1 | Shared files of the three crates |
| B to F | Oscillator and FM pair, filter and EQ, distortion and compressor, delay and reverb, decoder with a test encoder | The three files of Section 3.4 for each kernel |
| G, H, I | CPU1 worker and mailbox, timing with filler, statistics, and long runs, FFT driver | `cpu1.rs`, `timing.rs`, and `fft.rs` in `benchmark/`, and for H one new module in `vave-kernels` with the statistics and the input signals |
| J, K | Emulator scenarios, and the command of the host tool, which needs `vave-unit` | One new file in the runner, one in `vave-unit` |
| L, M | Modulation cases, which need `vave-mod`. Then the full load, which needs all other parts, the runs on the unit after the bootstrap session of the benchmark, and the results. | One file each in `vave-kernels`, and the research document |

## 8. Open Questions

1. Does the owner accept 40% for rendering on CPU0, and the longer control tick as the first cut? (Owner)
2. Which resets of the chip stop CPU1, and does the start of this project leave every recovery function working on the unit? `start()` of fm1-rust is not safe after the recovery core, and it reports no fault on CPU1 once the glue has replaced the vector (Section 4.2). A test on the unit decides both, after the start of this project exists.
3. Can the linker script select the kernels after link-time optimization? If not, wrappers in `vave-firmware` place them in RAM.
4. How long does the battery last? The long runs take 4 hours, so the exchange run and the multiply run have commands of their own.
5. Does the distortion need a compensation in the treble? Its antialiasing dampens quiet signals by 0.6 dB at 5 kHz and by 2.4 dB at 10 kHz (calculated). The first listening test decides. (Owner)

## 9. Security Considerations

The threat is a faulty build, and physical access is out of scope. USB messages and sample data are untrusted input. Commands carry no address, length, or other data, so they cannot make the image read or write flash. Records hold no identifier of the unit.

Unsafe code stays in `vave-firmware`, for CPU1, the mailbox, and the FFT unit. Each register needs a source (HW-2). The FFT unit writes to RAM by address, so its driver uses only fixed buffers. If both cores hang, the watchdog resets the unit. The recovery core holds CPU1 before it asks for download mode, and goes on if the hold does not read back. CPU1 can still defeat this, for example when it feeds the watchdog through P33, reports progress for CPU0, or overwrites the request after a failed hold. The rules of Section 4.2 forbid each of these, but nothing in the hardware enforces them, because CPU1 can write to all RAM that CPU0 uses. It is not known which resets stop CPU1.

## 10. References

- All pages were read on 2026-12-22 unless an entry says otherwise.
- [ADAA] Parker, Zavalishin, Le Bivic, "Reducing the aliasing of nonlinear waveshaping using continuous-time convolution", DAFx-16, 2016, <https://dafx16.vut.cz/dafxpapers/20-DAFx-16_paper_41-PN.pdf>.
- [BLEP] Valimaki, Pekonen, Nam, "Perceptually informed synthesis of bandlimited classical waveforms using integrated polynomial interpolation", JASA 131(1), 2012, <https://doi.org/10.1121/1.3651227>. Not accessible, so its text was not read.
- [BSP-CPU1] fm1-rust, `fm1/src/cpu1.rs`, `fm1/src/cpu1/boot.rs`, `fm1/README.md`, and the example `rticx-cpu1-audio`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [COMP] Giannoulis, Massberg, Reiss, "Digital Dynamic Range Compressor Design - A Tutorial and Analysis", JAES 60(6), 2012, <https://web.archive.org/web/20240119011141/https://www.eecs.qmul.ac.uk/~josh/documents/2012/GiannoulisMassbergReiss-dynamicrangecompression-JAES2012.pdf>.
- [COOKBOOK] Bristow-Johnson, "Audio EQ Cookbook", W3C Note, 2021-06-08, <https://www.w3.org/TR/audio-eq-cookbook/>.
- [FM] Chowning, "The Synthesis of Complex Audio Spectra by Means of Frequency Modulation", JAES 21(7), 1973, <https://web.eecs.umich.edu/~fessler/course/100/misc/chowning-73-tso.pdf>.
- [IMA] IMA, "Recommended Practices for Enhancing Digital Audio Compatibility in Multimedia Systems", 1992-10-21, <http://www.cs.columbia.edu/~hgs/audio/dvi/IMA_ADPCM.pdf>.
- [ISA-APP4] pi32v2-isa, `hw/fm1-2026-10-24-app4/README.md`, at 705af5e, <https://github.com/jvitkauskas/pi32v2-isa>.
- [MATRYOSHKA] matryoshka, `docs/measurements/2026-11-16-fpu.md`, 2026-11-16, at b890d2e, read on 2026-12-23, <https://github.com/glvno/matryoshka>.
- [MATRYOSHKA-EMU] matryoshka, "The timing model" in `docs/EMULATOR.md`, and `tools/emu/timing.txt`, at b890d2e, read on 2026-12-23, <https://github.com/glvno/matryoshka>.
- [PLATE] Dattorro, "Effect Design, Part 1: Reverberator and Other Filters", JAES 45(9), 1997, <https://ccrma.stanford.edu/~dattorro/EffectDesignPart1.pdf>.
- [RIFF] Microsoft, "New Multimedia Data Types and Data Techniques", 1994-04-15, <https://www.mmsp.ece.mcgill.ca/Documents/AudioFormats/WAVE/Docs/RIFFNEW.pdf>.
- [STMLIB] Gillet, stmlib, `dsp/polyblep.h`, 2017, MIT, <https://raw.githubusercontent.com/pichenettes/stmlib/master/dsp/polyblep.h>.
- [SVF] Simper, "Solving the continuous SVF equations using trapezoidal integration and equivalent currents", 2013, updated 2016, <https://web.archive.org/web/20250105215829/https://cytomic.com/files/dsp/SvfLinearTrapOptimised2.pdf>.
