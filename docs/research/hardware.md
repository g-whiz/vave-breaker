# FM-1 Hardware

| Field | Value |
| --- | --- |
| Status | Living document |
| Date | 2026-12-24 |
| Applies to | The M-VAVE FM-1, for the design of the firmware and of the hardware crates |

## Abstract

The FM-1 is built on a JieLi AC791N system on chip with two 32-bit cores, 578 KB of SRAM, no external RAM, and 1 MiB of flash. This document records its processor, memory, audio path, controls, and connections as published sources state them, with the confidence of each claim. It lists the hazards that affect audio code, where the sources conflict, and what has to be measured on the unit.

## 1. Scope

This document covers the hardware. `docs/research/device-safety.md` covers flashing and recovery, and `docs/research/feasibility.md` covers what the hardware can carry.

This project has read the flash of one unit (Section 4.2), timed instructions on it (Section 2.2), measured the clock of its own firmware (Section 2.3), and read the battery count (Section 8). Every other figure in this document comes from a source, and "measured" means that the source says it measured. The research was done on 2026-12-22, and Section 2.1 on 2026-12-23. It has two parts. The first read web pages, mostly through a tool that summarizes them. The second read the repositories of the main projects, and its result is used wherever the two disagree.

The Evidence column uses these words:

- Code: read in the source code or the documentation files of the cited project's repository.
- Datasheet: read in the chip maker's datasheet.
- Web: read on a web page, and not checked in a repository.
- Inferred: concluded here, and stated by no source.

A table without an Evidence column rests on web reading. Section 3.4 of `docs/writing-documentation.md` defines the confidence levels.

## 2. Processor

| Item | Value | Source | Evidence | Confidence |
| --- | --- | --- | --- | --- |
| Family | JieLi AC791N, internal name WL82 | [OPEN] | Web | High |
| Exact part | Probably AC7911B8 | Section 10 | Inferred | Medium |
| Cores | 2, pi32v2 instruction set, 32-bit | [DS11] [JLSDK] | Datasheet, Web | High |
| Clock under the V15 bootloader | 360 MHz | [BSP] `chip/fm1_clock.h` [WIKI-BOOT] | Code | High |
| Clock under M-Bootloader 3.1, which this unit has | 360 MHz by its source code and specification. The clock registers on this unit agree (inferred, Section 2.3). | [MBOOT] Section 3.2 | Code | High |
| Clock under the V16 bootloader | 320 MHz | [WIKI-BOOT] [EVENKEEL] | Code | High |
| Clock in download mode | 48 MHz, measured by this project (Section 2.2) | [MBOOT] Section 10.4 | Code | High |
| Rated clock | Up to 320 MHz. The vendor warns of an extreme risk above 396 MHz. | [DS11] [JL-CLOCK] | Datasheet, Web | High |
| Floating point | Single precision in hardware, double precision in software | [JL-FPU] | Web | High |
| Cost of `f32` operations | Add or multiply 1.6 to 2 cycles, divide 3 to 4, a multiply followed by an add 3 to 4. A multiply-add in another project's test took 4.9 to 5.3 (Section 10). | [ISA-PROBE] [ISA-PAIRS] [MATRYOSHKA] [EVENKEEL], measured by those projects | Code | High for add, multiply, and divide. Medium for multiply-add. |
| Cost of other instructions | 1 cycle for arithmetic on integers. A taken branch costs 6 cycles at the end of a loop and 9 forward on this unit in RAM (Section 2.2), and 6.3 to 10 in the sources (Section 2.1). | [ISA-LLVM] [ISA-PROBE] [EMU-COST] [MATRYOSHKA], measured by those projects | Code | High, except for branches |
| CPU SIMD | None documented. Section 3 describes the separate vector unit. | [JLSDK] | Web | Medium |
| Interrupts | 128 vectors, 4 priority levels, registered per core | [DS11] [JLSDK] | Datasheet, Web | High |

JieLi publishes datasheets and an SDK with some binary libraries. No register manual, instruction set manual, or errata sheet was found. The community reference [ISA] fills part of that gap.

### 2.1. Cost of Instructions

Two groups measured single instructions on an FM-1, with code and data in SRAM. A third timed whole loops and routines from a warm cache. The figures are cycles, so they leave out cache misses.

- pi32v2-isa timed blocks of 256 copies with the cycle counter of the core at 96 MHz [ISA-PROBE], and later loops with TIMER4 [ISA-LLVM].
- fm1-emu holds a cost model from another project's probes, in eighths of a cycle of 240 MHz [EMU-COST].
- matryoshka timed routines over blocks of 128 frames at 359.9 MHz, with interrupts off, and took the fastest of 8 runs [MATRYOSHKA].

The unit of [EMU-COST] is not a cycle of the processor. Times 1.5, its figures match the other source: 10.1 cycles for a divide, 2.1 for an `f32` addition, and 7.5 for a call. This fits a processor that ran at 360 MHz while the probes counted ticks of 240 MHz (inferred). The table shows the converted figures (calculated).

| Instruction | [ISA-PROBE] and [ISA-LLVM] | [EMU-COST], converted |
| --- | --- | --- |
| Integer arithmetic, move, shift | 1 | 0.9 |
| 32-bit constant in 6 bytes | 1.5 | 1.7 |
| Load | 2 | 1.9 |
| Store | 1.5 or 2 | 2.1 |
| 32-bit multiply | 2 | 2.8 |
| 64-bit product | 2 | 4.7 |
| Integer divide | 10 | 10.1 |
| `f32` add, subtract, multiply | 2, not pipelined | 2.1 |
| `f32` multiply-add, `f32` divide | 4, 4 | Not given, 3.9 |
| Branch, not taken | 1 | 1.3 |
| Branch, taken forward | 7.5 to 10 | 9.8 |
| Branch, taken backward | 7.5 to 10 | 7.1 |
| `goto` | 7.5 | 7.9 |
| Call, `goto`, and return together | 22.5 | 22.9 |
| Push and pop of one register | 6 | 6.8 |

An instruction that uses a result too early waits for it [ISA-LLVM]. This unit showed no wait for a loaded value (Section 2.2):

| Result of | Wait of a next instruction that uses the value | Wait of one that uses it in an address |
| --- | --- | --- |
| Integer arithmetic, move, shift, constant | 0 | 2 |
| Load, 32-bit multiply | 1 | 3 |
| `f32` arithmetic, 64-bit product, divide | 0 | Not measured |

An `f32` instruction that is marked to run in parallel with a load or a store costs what the longer of the two costs: 2 cycles for a multiplication with a load, and 4 for a multiply-add with a load [ISA-PAIRS]. That test ran on an SMK-37, whose AC791N belongs to the same family.

[MATRYOSHKA] measured these loops and routines, in cycles for each frame with the loop included:

| Loop or routine | Cycles per frame |
| --- | --- |
| One load and one integer addition | 10.3 |
| 8 dependent `f32` additions and subtractions | 23.2 |
| 8 dependent `f32` multiplications | 23.3 |
| 4 dependent `f32` divisions | 22.3 |
| 4 times an `f32` multiplication and an addition | 22.3 |
| One-pole filter | 18.4 |
| State variable filter | 21.4 |
| Oscillator with a parabolic sine | 28.5 |
| 2 to the power of x, as a polynomial of degree 5 | 48.6 |
| 2 biquad sections | 67.7 |

Subnormal numbers cost nothing extra there. The four arithmetic loops contain no load. With 2 cycles for an addition or a multiplication and 4 for a division, they leave 6.3 to 7.3 cycles for the branch that ends each pass, with its counter (calculated). The first loop also leaves 6.3 after 4 cycles for the load, the addition, and the counter or a wait. The smaller costs that [MATRYOSHKA] gives for single operations come from subtracting this first loop, whose load and addition the others do not have (inferred).

The emulator of matryoshka has a timing model with similar costs: 7.5 cycles for a taken branch, 2 for a load or a store, and 1.6 for an `f32` addition [MATRYOSHKA-EMU]. Two numbers of the model are fitted to measurements: 720 cycles for a cache miss, and 0.1 cycle more for each instruction on either core while both work. Three builds that the fit did not use had 88 to 120 phases each. The mean times of the model were 1.03, 0.95, and 0.95 times those of an FM-1, with errors of 5.5 to 9.0% rms.

These waits and the price of a taken branch show that the processor is pipelined (inferred). No document of the chip maker about its pipeline was found, and the datasheet [DS11] does not mention one.

The cost of a branch does not depend on the directions that it took before, so no branch prediction shows. This holds for a short loop in RAM at 48 MHz. This project measured the same loop with branches that are always taken, never taken, alternating, and random (Section 2.2.2). Alternating and random directions cost the same, exactly the mean of always and never. [EMU-COST] measured 7.1 cycles for a taken backward branch and 9.8 for a forward one, and explains the difference with a prediction of loops. This project measured 6 and 9. The cost can depend on the direction of the jump without any prediction, and the cause of the difference is not known. The instruction set has `btbclr`, whose name suggests a branch buffer and whose effect is open [ISA-GAPS].

One point is open. Two independent additions took 2 cycles [ISA-PROBE]. The compiler of [ISA-LLVM] can mark an instruction to run in parallel with a 16-bit load or store, and its authors measured a gain of about 4%.

The hardware loop `rep` has no branch. One `rep` runs its body at most 32 times, and no interrupt is taken inside it [ISA-PROBE].

The chip maker gives about 2.41 CoreMark/MHz and describes its runs as dual-core, at 320 MHz [JL-BENCH] (web, Medium).

### 2.2. Measurements on This Unit

Two versions of the timing program (`docs/design/ram-timing.md`) ran on 2026-12-23. The first one timed single instructions and older kernels, and the second one also the loads. Compare no kernel of one with the other: the kernels changed in between, and level 3 changed its meaning. In the first version it raised the whole program, and in the second only `vave-dsp` and `vave-mod`.

#### 2.2.1. First Version

This project measured the figures of this section on 2026-12-23, on the unit of Section 4.6 of `docs/research/device-safety.md`. The program was `vave-ram-timing` at commit `ab7fa1e`, once built with `opt-level = "s"` and once with `opt-level = 3`. The SHA-256 of the two files start with `5220218c` and `e2ccf667`.

The method is that of `docs/design/ram-timing.md`. The program ran in download mode on CPU0, with code and data in SRAM and therefore without a cache. The cycle counter of the core and TIMER4 both timed each sample. They agreed within 0.03 cycles for each instruction, and their ratio gave a clock of 48.00 MHz. Each figure is the median of 24 samples, or of 8 for `mod-full-8`, less an empty sample.

The kernel `mod-full-8` exists only in the measured versions. The present kernel `mod-two-tracks` runs 4 voices on each of 2 tracks, so its cost is another one.

A sample of single instructions holds 256 copies. The largest and the smallest sample differed by at most 3 cycles. Both builds gave the same figures within 0.02 cycles:

| Instruction | Cycles |
| --- | --- |
| Integer addition | 1.00 |
| 32-bit constant in 6 bytes | 1.50 |
| Branch, not taken | 1.00 |
| Branch, taken forward over one instruction | 9.00 |
| Loop that is only a branch with its counter, for each pass | 6.00 |
| Loop of an addition and a branch, for each pass | 7.00 |
| Load from one address | 2.02 |
| Load, and an addition that uses the value | 3.02 |
| Store to one address | 2.01 |
| `f32` addition, `f32` multiplication | 2.01, 2.01 |
| `f32` multiply-add, `f32` divide | 4.01, 4.01 |
| Call and return | 15.02 |

These figures agree with those of [ISA-PROBE] and [ISA-LLVM], except for three points:

- A branch that ends a loop costs 6 cycles, less than any source gives.
- A taken forward branch costs 9 cycles, which lies between 7.5 and 10.
- A load and an addition that uses its value cost 3 cycles, so no wait shows. The table of waits in Section 2.1 would give 4.

Compiled kernels cost this much. All outputs were equal to those of the emulator, bit for bit:

| Kernel | Unit | `"s"` | 3 |
| --- | --- | --- | --- |
| Oscillator | Cycles per frame | 54.2 | 23.6 |
| Filter | Cycles per frame | 91.4 | 88.5 |
| EQ | Cycles per frame | 279.9 | 269.5 |
| Drum hit, a compressed sample with a tone of 2 oscillators | Cycles per frame | 526.7 | 340.8 |
| Modulation of 8 voices on one track, the old kernel `mod-full-8` | Cycles per control tick | 58,025 | 36,897 |

Interrupts were not masked, but the samples show no sign of a periodic one:

- All 24 samples of the EQ took the same time, 0.7 ms, and so did those of the filter.
- The samples of the drum hit and the modulation vary about as much in the emulator, which has no interrupts. The largest and the smallest sample differ by this many cycles:

| Kernel | Unit at `"s"` | Emulator at `"s"` | Unit at 3 | Emulator at 3 |
| --- | --- | --- | --- | --- |
| Drum hit | 409 | 394 | 471 | 459 |
| `mod-full-8`, the old kernel | 1,020 | 907 | 563 | 478 |

An interrupt that adds the same time to every sample would not show in this comparison. The second version measured that directly.

These limits apply:

- The clock was 48 MHz. Whether a load or a store takes the same number of cycles at 320 MHz is open.
- The figures hold no cache miss, no work of CPU1, and no DMA for audio.
- One unit was measured, and each build ran once.
- Every load and store used one address, and every branch had a constant direction.

#### 2.2.2. Second Version

The program was built from commit `a9cd1b7`, and each of its two builds ran once, on the same unit and by the same method. The SHA-256 of the two files start with `d4c0a3df` for `"s"` and `188f0d2a` for 3. Each load has 8 samples, one for each block. All outputs were equal to those of the emulator, bit for bit.

The instructions of the first version gave the same figures again. These are new, and both builds gave the same figures:

| Case | Cycles |
| --- | --- |
| Load, and an addition that does not use the value | 2.52 |
| Loop with a branch that is always taken, for each pass | 16.02 |
| The same loop with a branch that is never taken | 11.01 |
| The same loop with alternating directions | 13.52 |
| The same loop with random directions | 13.52 |

- An addition that uses the loaded value costs half a cycle more than one that does not. Two loads in a row cost 2.02 each. The cause is not known.
- A sample of 239,987 cycles, which is 5 ms, took 3 cycles more than expected at both levels. No interrupt shows in it.

The single kernels cost this much:

| Kernel | Unit | `"s"` | 3 |
| --- | --- | --- | --- |
| Oscillator | Cycles per frame | 21.1 | 13.1 |
| Filter | Cycles per frame | 53.7 | 50.5 |
| EQ | Cycles per frame | 183.1 | 157.9 |
| Drum hit | Cycles per frame | 176.2 | 183.7 |
| Modulation of 8 voices on one track, the old kernel `mod-full-8` | Cycles per control tick | 18,365 | 16,185 |

A block of each load cost this many cycles on CPU0. Section 5.1 of `docs/design/benchmark.md` describes the loads. These figures include the 51 cycles of an empty sample, which the figures of the instructions and single kernels leave out:

| Load | Slowest at `"s"` | Mean at `"s"` | Slowest at 3 | Mean at 3 |
| --- | --- | --- | --- | --- |
| Full load, `load` | 1,310,682 | 1,166,450 | 1,176,281 | 1,036,094 |
| Full load without the fade of replaced hits | 1,098,481 | 1,066,978 | 970,340 | 939,685 |
| Busy load, `load-busy` | 1,018,594 | 1,004,408 | 886,694 | 874,406 |
| One break track | 186,421 | 167,342 | 173,031 | 153,090 |
| One drum track | 344,849 | 284,225 | 324,119 | 265,584 |
| One synthesizer track | 200,855 | 197,032 | 179,676 | 176,439 |

- The fade of the replaced hits adds 212,201 cycles to the slowest block at `"s"` and 205,941 at 3. In the mean of 8 blocks it adds 99,472 and 96,408, by the sums of the stages.
- Level 3 takes 10% off the slowest block of the full load and 13% off that of the busy load (calculated).

These limits apply, besides those of the first version:

- One core rendered each load alone, from RAM, without a cache and at 48 MHz. The figures are therefore no proof that a load fits at 320 MHz.
- The kernels are those of commit `a9cd1b7`. Since then, the busy load has got 2 drum hits that replace others, a ring-down has taken the place of the fade of the replaced hits, and the break track plays one slice that replaces another.

### 2.3. Clock of the Firmware on This Unit

This project measured the clock on 2026-12-24, in the session of Section 4.9 of `docs/research/device-safety.md`, which names the unit, the build, and the commits. The firmware measures it at each start by timing 32,768 additions with TIMER4 (Section 3.4 of `docs/design/clock-and-status.md`).

- The result was "the firmware switched the clock to 320 MHz", so the switch from 360 to 320 MHz works on this unit.
- The clock was 319.9 to 320.2 MHz, if an addition takes one cycle. The records in RAM after two proofs held 2,457 and 2,458 ticks of the 24 MHz crystal, which are 320.1 and 319.9 MHz (calculated). The status answers after restarts gave 319.9 and 320.2 MHz, and the latter means 2,456 ticks (calculated).
- The firmware switches only if it finds the clock registers as the V15 bootloader leaves them, apart from reserved bits. M-Bootloader 3.1 therefore hands over that state, which means 360 MHz (inferred). The speed before the switch was not measured.

One unit was measured, with the test build.

## 3. FFT and Other DSP Units

The chip has a fixed-point unit that computes FFTs and vector operations. Community projects have driven it on an FM-1 [EMU-102] [DOCK].

| Item | Value | Source | Confidence |
| --- | --- | --- | --- |
| Registers | CON `0x1EE0400`, CADR `0x1EE0404`, CONST `0x1EE0408` | [DOCK] | High |
| Operation | CADR points to a descriptor in internal RAM. CON starts the job and reports that it is done. | [DOCK] [JLSDK] | High |
| Sizes | 10 to 2,048 points, with factors 2, 3, and 5 | [EMU-102] [JLSDK] | High |
| Format | 32-bit integers with a 29-bit data path. Results wrap at plus or minus 2^28. | [EMU-102] | High |
| Scaling | The forward transform is not scaled. The inverse is divided by 2^floor(log2 N). | [EMU-102] | High |
| Time for a real FFT | 256 points in 8.6 us, 1,024 points in about 40 us | [EMU-102], measured by that project | High |
| Vector operations | Add, multiply, complex multiply, multiply-accumulate, dot product, and maximum on 8, 16, and 32-bit integers | [JLSDK] | High |
| Sharing | The vendor driver takes one lock for FFT and vector jobs, so jobs from two cores run one at a time | [JLSDK] | High |
| Hardware EQ | About 26 to 34 cycles per sample and section | [EMU-102] | Medium |
| Hardware sample rate converter | About 700 cycles per output sample and channel | [EMU-102] | Medium |

The cycle counts of [EMU-102] are ticks of a 240 MHz clock, not CPU cycles. A 256-point real FFT takes 2,068 ticks, which is about 3,100 CPU cycles at 360 MHz (calculated).

No source shows this unit doing audio processing on the FM-1. fm1-tona drives it for a spectrum display only [TONA].

## 4. Memory

### 4.1. RAM

| Item | Value | Source | Evidence | Confidence |
| --- | --- | --- | --- | --- |
| Total SRAM | 578 KB | [JLDOC] | Web | High |
| Main region | `0x01C00000..0x01C80000`, 512 KiB, with the top reserved | [BSP] `chip/fm1_flash_policy.h` | Code | High |
| Usable in the h1 layout | 475,136 bytes, which is 464 KiB. h1 uses 416,220 of them. | [H1] `docs/ARCHITECTURE.md` | Code | High |
| Usable with fm1-rust | One region of 496 KiB, of which up to 480 KiB is left after the default stacks | [RUST-BSP] | Code | High |
| Read time | About 35 ns for a 32-bit read, perhaps with loop overhead included | [WIKI-MEM] | Web | Medium |
| External RAM | None | [OPEN] [WIKI-HW] | Web | High |
| Data cache as RAM | 1 to 7 of the 8 ways, 4 KiB each, at `0x01F28000` | [BSP] `chip/fm1_cache_ram.h` | Code | High |

### 4.2. Flash

| Item | Value | Source | Evidence | Confidence |
| --- | --- | --- | --- | --- |
| Size | 1 MiB of SPI NOR flash, for code, samples, projects, and the unit's own data | [BSP] | Code | High |
| Chip identifiers | `0x856014` (Puya P25Q80) or `0xB36014` (UC25HQ80, on newer units) | [BSP] `chip/fm1_flash.h` | Code | High |
| Execution | Code runs in place from a window at `0x02000000`, through the cache | [WIKI-MEM] [OPEN] | Web | High |
| Cache miss | About 1.29 us for a 64-byte line, or roughly 50 MB/s (derived). Another project cites about 480 cycles for 64 bytes of sequential code, which is 1.33 us at 360 MHz (calculated). | [EMU] [MATRYOSHKA-EMU] | Code | Medium |
| Sector erase | 4 KiB in 17 to 18 ms with interrupts off | [WIKI-FLASH] | Web | High |
| Page program | 1.70 ms with interrupts off | [WIKI-FLASH] | Web | Medium |
| Sliced erase | 21 to 25 ms per sector, with interrupts off for at most about 1 ms at a time | [WIKI-FLASH] | Web | Medium |

Execution from flash stops while the flash is erased or programmed, so all code that runs during that time must be in RAM [BSP].

This is the stock V15 layout, as the community wiki states it ([WIKI-FLASH], code, High). Each range excludes its end.

| Range | Stock use |
| --- | --- |
| `0x00000..0x04000` | Boot area: flash header, bootloader, and configuration with the chip key |
| `0x04000..0x93000` | Application |
| `0x93000..0xE9000` | Configuration store. On one unit its data was at `0xE8000`, with radio calibration in it, of which one record is measured per unit. |
| `0xE9000..0xEA000` | Bluetooth address and pairing |
| `0xEA000..0xFC000` | User patches and resources |
| `0xFC000..0xFF000` | None listed. Firmware of the Felucca family keeps settings here, and h1 has two sectors at `0xFC000` ([H1] `app/app.h`). |
| `0xFF000..0x100000` | Unit data named `key_mac` |

V16 lays the flash out differently, and its application ends at `0xA9000` [WIKI-REC]. Community firmware uses the ranges above `0x93000` in its own ways, so data from an earlier firmware can be anywhere there.

This project read the whole flash of this unit twice on 2026-12-22, with identical results. The unit ran stock V15, which the owner had reinstalled after community firmware. The method is in Section 4.5 of `docs/research/device-safety.md`. The board revision and the clock were not recorded. The flash chip is `0xB36014`.

Later on the same day, M-Bootloader replaced the stock content of `0x00000..0x04000`, and nothing else changed (Section 4.6 of `docs/research/device-safety.md`). The table shows the state before that.

| Range | Content on this unit |
| --- | --- |
| `0x00000..0x94000` | In use |
| `0x94000..0xE8000` | Blank, which means that every byte is `FF`. This includes the range where an update is staged. |
| `0xE8000..0xF2000` | In use. `0xE8000` starts with `55 AA AA 55`, as on the unit in [WIKI-FLASH], and has 143 bytes that are not `FF`. The sector at `0xE9000` has 10. |
| `0xF2000..0xFA000` | Blank |
| `0xFA000..0xFE000` | In use. The settings of h1 may be what is left at `0xFC000` (inferred). |
| `0xFE000..0x100000` | Blank, including `key_mac` |

The unit works with `key_mac` blank. No source that was read says whether that is normal on an FM-1. These three come closest (code, Medium):

- The stock package holds only `FF` for this sector ([BASE-BLE] Section 1).
- With no factory address there, stock V15 makes a Bluetooth address at its first start and stores it at `0xE9000`. The fm1-base project saw this in an emulator ([BASE-BLE] Section 11).
- M-Unbricker describes the sector as the factory Bluetooth address "where present" ([UNBRICKER] `rescue/README.md`).

## 5. Audio Output

| Item | Value | Source | Confidence |
| --- | --- | --- | --- |
| Path | I2S (ALNK0) with DMA to an external stereo DAC, 24-bit | [OPEN] [BSP] | High |
| DAC | Probably a Cirrus Logic CS4344, read from a photo | [WIKI-AUDIO] | Medium |
| Sample rate | 44.1 kHz nominal, 24 MHz / 544 = 44,117.6 Hz actual | [BSP] `boards/fm1/fm1_audio.h` | High |
| Block in the vendor SDK | 128 frames, which is 2.9 ms | [OPEN] | High |
| Sample format | Interleaved stereo, signed Q23 in 32-bit words | [BSP] | High |
| Outputs | 3.5 mm stereo jack, and a built-in speaker that a plug in the jack mutes | [MAN] | High |
| Jack detection | PB5 reads 0 when a plug is inserted | [BSP] | High |
| Analogue inputs | None | [OPEN] | High |

With nothing plugged into the jack, the unit plays through the built-in speaker. fm1-rust states that a plug mutes the speaker ([RUST-BSP] `fm1-audio/README.md`), and an owner reports the speaker working ([WIKI-TEAR]). It was not tested here (code and web, High).

Firmware can silence the speaker by sending zeros, which silences the jack too. No source shows a pin that mutes the speaker or its amplifier. PC6, which one source calls a codec reset, is the I2S data line ([WIKI-AUDIO], code, High).

The chip reads MASTER through an ADC on pin PB6, so its position changes the volume only when the firmware applies it ([WIKI-CTRL], code, High). When the firmware hangs, the DMA repeats the last block and nothing silences it ([BSP] `boards/fm1/fm1_audio.h`, code, High).

## 6. Controls and Display

| Item | Value | Source | Confidence |
| --- | --- | --- | --- |
| Keys | 27, from F3 to G5, each with an LED | [MAN] [OPEN] | High |
| Key velocity | No dedicated sensor. Community code derives velocity from the ADC on all keys, and pressure on the lower 20. | [WIKI-CTRL] | Medium |
| White and black keys | 16 white and 11 black | [RUST-BSP] `fm1/src/panel/state.rs`, code | High |
| Buttons | 14, each with an LED | [MAN] | High |
| Names of the buttons | OCT-, OCT+, FX, SEL, ENV, LFO, EDIT, GLO, HOME, SAVE, ARP, SEQ, PLAY/STOP, and REC. This is the order of the button numbers in the code, not the layout of the panel. | [RUST-BSP] `fm1/src/panel/controls.rs`, code | High |
| Encoders | 7, endless, with no push switch | [MAN] [WIKI-CTRL] | High |
| Names of the encoders | SELECT, PRESETS, ALGORITHM, and 1 to 4 | [RUST-BSP] `fm1/src/panel/controls.rs`, code | High |
| MASTER | Potentiometer, 10-bit | [OPEN] [BSP] | High |
| Screen | 1.54 inch, 240 x 240 pixels, RGB565, ST7789 class | [MAN] [OPEN] | High |
| Screen bus | Write-only SPI with DMA. A full frame takes about 77 ms at 12 MHz. | [BSP] [EMU] | High |
| Panel revisions | Newer units need the vendor's full start-up sequence and perhaps a 12 MHz bus | [WIKI-DISP] | Medium |

The backlight pin PA2 also enables the key matrix ([BSP] [WIKI-DISP], Medium), so firmware cannot turn the backlight off and still read the keys (inferred).

## 7. Connections

| Item | Value | Source | Evidence | Confidence |
| --- | --- | --- | --- | --- |
| USB | Full speed, 12 Mbit/s, in every FM-1 project found | [BSP] `chip/fm1_usb.h` | Web | High |
| USB endpoints | EP0 plus four in community code, which puts audio on EP4 | [BSP] | Web | High |
| USB audio | h1 sends 10 channels at 44.1 kHz, from the unit to the host only | [H1] `README.md` | Code | High |
| Largest audio packet | 920 bytes for 10 channels of 16-bit audio, of 1,023 allowed per 1 ms | [BSP] `chip/usb.c` | Web | High |
| Host support for 10 channels | macOS, iPadOS, and Linux. Windows may refuse it. | [HORTATOR] | Web | Medium |
| USB host mode | The port supplies no power | [WIKI-USB] | Web | Medium |
| MIDI | USB, Bluetooth LE, and a 3.5 mm TRS input. There is no TRS output. | [MAN] [BSP] | Web | High |
| Radio | Bluetooth and Wi-Fi in the chip | [DS11] | Datasheet | High |

## 8. Power and Debugging

| Item | Value | Source | Confidence |
| --- | --- | --- | --- |
| Battery | 3.7 V, 2,000 mAh. The unit runs from it, so cutting USB power does not reset the unit. | [MAN] [LUNAR] | High |
| Power switch | Slide switch that cuts the chip's power with the battery in, according to one project | [LUNAR] | Medium |
| PB1 | Battery measurement. Held low for 8 s it resets the chip, so firmware never drives it low. | [BSP] [DS11] | High |
| Watchdog | 1 ms to 32 s, with a direct reset option | [JL-WDT] | Medium |
| Debug header | None found on the board. The vendor keeps its debug interface for internal use. | [WIKI-HW] [JL-SDTAP] | Medium |

The core has a cycle counter at `0x01EEE218`, and counters of stalls for fetches, reads, and writes at `0x01EEE200`, `0x01EEE208`, and `0x01EEE210` ([BSP] `chip/fm1_perf.h`, code, High). They stand still until bits 0 to 2 of `DBG_CON` at `0x01EEE344` are set. The file says that nobody knows whether these bits are safe while an application runs, because they may also arm fault exceptions. The chip maker's SDK has code that sets bits 0 to 2 for CPU0 and bits 8 to 10 for CPU1 and then reads the counters of both cores, but `#if 0` turns it off [JL-DEBUG]. It shows that the maker foresaw this use and not that it is safe. The probe of [ISA-PROBE] set the bits for short tests in an application of its own, which ran from RAM with one core, and reports no fault from them. The timing program of this project set them too, in the ROM of this unit at 48 MHz (Section 2.2), and no fault followed.

With no debugger, all feedback comes through USB, the screen, the LEDs, and the audio output.

Firmware reads the battery as a raw ADC count on PB1. fm1-rust samples it about ten times per second and gives no voltage for it ([RUST-BSP] `fm1/src/panel/controls.rs`, code, High). What a count means in volts is open [WIKI-PWR].

On this unit, the count was 620 at the start of the session of Section 4.9 of `docs/research/device-safety.md` and 617 about 65 minutes later (measured by this project on 2026-12-24). The unit charged during some pauses in that time, so the two counts do not show how long the battery lasts.

No source confirms a signal that shows charging:

- fm1-rust reads whether 5 V is present and the flags of the charger inside the chip. It warns that a separate charger on the board may work independently of these flags ([RUST-BSP] `fm1/src/power.rs`, code, High).
- Stock V13 reads bit 1 of `0x51004` around each battery reading. The wiki reports that FM-1-RE takes it for a charger or USB flag, and calls that a guess ([WIKI-PWR], code, Low).

## 9. Hazards for Audio Code

- CPU1 misreads shared RAM now and then on some units, more often under load. felucca-bsp gives each job a check word and runs only the next job number. Its default on a failure is a crash record and a reboot, with an option to continue on one core ([BSP] `chip/fm1_cpu1.h`, code, High).
- Some units misread flash and SRAM at the bootloader's core voltages when both cores are busy (web, Medium). fm1-rust raises both supplies at start-up and states that it cannot confirm the voltages under load ([RUST-BSP], code, High).
- One project reports that two cores at 360 MHz crashed on some units and that 320 MHz did not ([SKIFF], web, Medium). Section 4.6 of `docs/research/device-safety.md` describes a similar report under M-Bootloader.
- 64-bit multiplies inlined among loads can leave a register one bit off. In felucca-bsp's tests on an FM-1, 16-bit loads beside such multiplies crashed the firmware within a minute, and 32-bit loads gave 2 errors in 4 billion. The same multiplies in functions that are not inlined ran for 8 minutes without a fault. The tests ran at 360 MHz, and the source does not know whether 320 MHz is free of the fault ([BSP-CPU], measured by that project, code, Medium). The Rust compiler does not avoid the pattern (Section 2.4 of `docs/research/rust-toolchain.md`).
- Misaligned loads and stores fault ([DOCK-3], web, Medium).
- Code that runs from flash is slow on a cache miss. DUB-1's peaks fell by 6 to 35% after its hot code moved to SRAM ([WIKI-PERF], web, Medium).
- USB DMA can write past the end of its buffer, according to fm1-rust ([RUST-DMA], web, Medium).

## 10. Conflicts Between Sources

| Topic | Conflict | Handling |
| --- | --- | --- |
| Exact part | AC7911B [AROUM] or AC7911B8 [FELUCCA-NOTE]. The AC7911B datasheet lacks pins that working FM-1 code uses. | AC7911B8 is assumed. Nothing in the design depends on it. |
| Clock by bootloader | The web research credited felucca-bsp with both figures. Its code names 360 MHz for M-VAVE's bootloader and does not mention V15 or V16. | The wiki and Evenkeel are cited for the versions. |
| CPU clock in tools | FM-1-RE, fm1-tona, and fm1-emu assume 240 MHz | The device figures stand. An emulator result at the default clock is not a device timing. |
| Raised core voltage | The web research said that felucca-bsp raises the voltage before it starts CPU1. Its code defines the functions and never calls them. | Section 9 credits fm1-rust, whose documentation describes the step. Evenkeel also raises both supplies. |
| Core voltage values | 1.60 V and 1.38 V by register setting [BSP], or 1.40 V and 1.20 V by probe [WIKI-PWR] | Open |
| Core count | FM-1-RE says one core | Two. The datasheet and running firmware agree. |
| DAC | FM-1-RE describes the chip's internal DAC | External I2S DAC, as working code uses |
| Floating point | One project says there is no FPU [FOMA] | There is one. The vendor's documentation and [ISA] agree. |
| Data cache | 24 KB, 32 KB, and different ways and line sizes in different sources | 32 KiB in 8 ways, from felucca-bsp's code and the chip maker, who gives the same for the instruction cache [JL-BOARD]. The line size is open: `cache.h` of the SDK defines `CACHE_LINE_COUNT` as 32 [JL-CACHE], and a probe found 64 bytes ([EMU] `XipCache`). The model of [MATRYOSHKA-EMU] uses 4 ways of 64-byte lines, which fitted an FM-1 better than 8 ways of 32-byte lines. |
| SRAM total | 578 KB in all, 512 KiB in the main region | Both can hold. No source itemizes the difference. |
| High-speed USB | Excerpts of the AC7911B8 datasheet list it, on other pins | Full speed is assumed. No source shows those pins wired. |
| USB endpoints | A vendor header allows 5. Community code uses EP0 to EP4. | Consistent if the 5 includes EP0 (inferred) |
| `f32` multiply-add | 3.0 cycles for a multiply followed by an add, equal to a divide in the same test [MATRYOSHKA], or 4.9 to 5.3 cycles [EVENKEEL] | 4 cycles, which [ISA-PAIRS] measured for a multiply-add and for a multiplication followed by an addition. The loop of [MATRYOSHKA] fits it when the branch costs 6.3 cycles (Section 2.1). The gap to [EVENKEEL] is unexplained. A divide also costs 4 cycles [ISA-PROBE]. This unit gave 4.01 for both (Section 2.2). |
| Address of Hortator | Version 0.25.0 at codeberg.org/armin/hortator, or version 1.0.1 at github.com/DeadActive/hortator, which the catalogue of fm1-emu also names | Open. Web research found the note on Windows at both addresses. |
| Integer divide | 10 cycles [ISA-PROBE] [EMU-COST] or 65 to 70 [AUN] | 10 cycles, because two separate probes agree (Section 2.1) |
| Taken branch | Section 2.1 | 6 cycles at the end of a loop and 9 forward, which this unit gave in RAM (Section 2.2). A changing direction is open. |
| Battery voltage | 3.7 V [MAN] or 5.7 V in one press review | 3.7 V. The review looks like an error. |

## 11. Open Questions

Questions 1 to 9 and 12 need the unit. The first five shape the design.

1. Which panel revision does this unit have? The clock that M-Bootloader 3.1 sets, which was also part of this question, is in Section 2.3.
2. Does its CPU1 misread shared RAM in a long two-core memory test?
3. How fast can code stream samples from flash while code also runs from flash?
4. What do the FFT unit and the hardware EQ cost from Rust, and what does `f32` code cost at 320 MHz from flash, on each core? Section 2.2 answers the last part for CPU0 at 48 MHz in RAM only.
5. Does 10-channel USB audio run while the DAC plays?
6. Can CPU1 use the FFT unit, and does the unit need aligned buffers?
7. What is the interrupt latency while both cores and DMA use SRAM?
8. How loud is the speaker at full scale, and what does the headphone amplifier deliver?
9. Does the slide switch cut the chip's power? The RAM lost its records while the unit was off for a few seconds (Section 4.9 of `docs/research/device-safety.md`), which suggests that it does (inferred).
10. Are the two addresses given for Hortator the same project?
11. Is a blank `key_mac` normal on an FM-1, or did this unit lose its content (Section 4.2)? Backups of other units would show it.
12. Which signal shows that the battery is charging (Section 8)? A comparison of the readings with the 5 V of the USB port on and off would show it.

## 12. References

Pages were read on 2026-12-22 unless an entry says otherwise. A date in an entry is the date of the source, and "undated" means that it shows none. "main" and "master" are the default branches on that day.

- [AROUM] fm1-custom-fw, undated, <https://github.com/aroum/fm1-custom-fw/blob/main/REVERSE_ENGINEERING.md>.
- [AUN] aun issue 538, 2026-12-13, <https://github.com/toyoshim-i/aun/issues/538>.
- [BASE-BLE] fm1-base, `docs/bt/BLE-HW-FACTS.md`, main, <https://github.com/charlesvestal/fm1-base>.
- [BSP] felucca-bsp, main at c72d40e, <https://github.com/hugelton/felucca-bsp>.
- [BSP-CPU] felucca-bsp, `docs/CPU.md`, main, <https://raw.githubusercontent.com/hugelton/felucca-bsp/main/docs/CPU.md>.
- [DOCK] fm1-dock, `probes/hwdsp.c`, undated, <https://raw.githubusercontent.com/joakimeriksson/fm1-dock/main/probes/hwdsp.c>.
- [DOCK-3] fm1-dock pull request 3, 2026-10-25, <https://github.com/joakimeriksson/fm1-dock/pull/3>.
- [DS11] JieLi, AC7911B datasheet V1.4, 2025-01-13, <https://gitee.com/Jieli-Tech/fw-AC79_AIoT_SDK/raw/release/AC79NN_SDK_V1.2.0/doc/datasheet/AC791N%E8%A7%84%E6%A0%BC%E4%B9%A6/datasheet/AC7911B_Datasheet_V1.4.pdf>.
- [EMU] fm1-emu, master, <https://github.com/joakimeriksson/fm1-emu>.
- [EMU-COST] fm1-emu, comment of `op_cost8` in `crates/fm1-core/src/lib.rs`, at c782d1e, read on 2026-12-23, <https://github.com/joakimeriksson/fm1-emu>.
- [EMU-102] fm1-emu pull request 102, merged 2026-10-28, <https://github.com/joakimeriksson/fm1-emu/pull/102>.
- [EVENKEEL] Evenkeel, 2026-12-04, <https://github.com/BestChickCorea/evenkeel-fm1>.
- [FELUCCA-NOTE] Article by Felucca's author, undated, <https://note.com/kurogedelix/n/n225a8e2374cd?hl=en>.
- [FOMA] foma, undated, <https://github.com/konsumer/foma>.
- [H1] h1, main, <https://github.com/jakehandy/h1>.
- [HORTATOR] Hortator 0.25.0, 2026-10-27, <https://codeberg.org/armin/hortator>.
- [ISA] pi32v2-isa, main, <https://github.com/jvitkauskas/pi32v2-isa>.
- [ISA-PROBE] pi32v2-isa, exception and timing probe, 2026-11-15, <https://raw.githubusercontent.com/jvitkauskas/pi32v2-isa/main/hw/fm1-2026-11-15-excprobe/README.md>.
- [ISA-GAPS] pi32v2-isa, `docs/GAPS.md`, at 705af5e, read on 2026-12-23, <https://github.com/jvitkauskas/pi32v2-isa>.
- [ISA-PAIRS] pi32v2-isa, hardware run on an SMK-37, 2026-12-10, at 705af5e, read on 2026-12-23, <https://github.com/jvitkauskas/pi32v2-isa/blob/main/hw/smk37-2026-12-10-fp-pairs/README.md>.
- [ISA-LLVM] pi32v2-isa, `docs/LLVM.md`, "Instruction costs" and "Waits for a result", 2026-12-20, at 705af5e, read on 2026-12-23, <https://github.com/jvitkauskas/pi32v2-isa>.
- [JL-BENCH] JieLi, BenchMark, undated, read on 2026-12-23, <https://doc.zh-jieli.com/AC79/zh-cn/master/module_example/system/BenchMark.html>.
- [JL-BOARD] JieLi, overview of the board, undated, read on 2026-12-23, <https://doc.zh-jieli.com/AC79/zh-cn/master/board_description/board_overview/index.html>.
- [JL-CACHE] JieLi SDK V1.2.0, `cache.h`, read on 2026-12-23, <https://gitee.com/Jieli-Tech/fw-AC79_AIoT_SDK/tree/release/AC79NN_SDK_V1.2.0>.
- [JL-CLOCK] JieLi, system clock, undated, <https://doc.zh-jieli.com/AC79/zh-cn/master/module_example/system/system_clock.html>.
- [JL-DEBUG] JieLi SDK V1.2.0, `cpu_effic_init` in `cpu/wl82/debug.c`, read on 2026-12-23, <https://gitee.com/Jieli-Tech/fw-AC79_AIoT_SDK/blob/release/AC79NN_SDK_V1.2.0/cpu/wl82/debug.c>.
- [JL-FPU] JieLi, hardware floating point, undated, <https://doc.zh-jieli.com/AC79/zh-cn/master/module_example/system/%E7%A1%AC%E4%BB%B6%E6%B5%AE%E7%82%B9.html>.
- [JL-SDTAP] JieLi, SDTAP, undated, <https://doc.zh-jieli.com/AC79/zh-cn/master/module_example/system/SDTAP.html>.
- [JL-WDT] JieLi, exceptions and watchdog, V1.1.0, <https://doc.zh-jieli.com/AC79/zh-cn/release_v1.1.0/module_example/system/exception.html>.
- [JLDOC] JieLi, AC79 overview, V1.0.3, <https://doc.zh-jieli.com/AC79/zh-cn/release_v1.0.3/getting_started/overview/index.html>.
- [JLSDK] JieLi SDK V1.0.3, third-party mirror, <https://raw.githubusercontent.com/jeffreywugz/fw-AC79_AIoT_SDK/release/AC79NN_SDK_V1.0.3/>.
- [LUNAR] Lunar Modulator, handoff notes, undated, <https://raw.githubusercontent.com/ip2k/lunar-modulator/main/HANDOFF.md>.
- [MAN] M-VAVE, FM-1 manual, undated, <https://m.media-amazon.com/images/I/A1WOydif9HL.pdf>.
- [MATRYOSHKA] matryoshka, `docs/measurements/2026-11-16-fpu.md`, 2026-11-16, at b890d2e, read on 2026-12-23, <https://github.com/glvno/matryoshka>.
- [MATRYOSHKA-EMU] matryoshka, "The timing model" in `docs/EMULATOR.md`, and `tools/emu/timing.txt`, at b890d2e, read on 2026-12-23, <https://github.com/glvno/matryoshka>.
- [MBOOT] M-Bootloader specification, 2026-12-21, <https://raw.githubusercontent.com/jvitkauskas/m-bootloader/main/docs/SPEC.md>.
- [OPEN] M-VAVE, FM1 Open SDK, main, <https://github.com/m-vave/fm1_open>.
- [RUST-BSP] fm1-rust, `fm1/README.md`, main at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [RUST-DMA] fm1-rust, USB DMA notes, main, <https://raw.githubusercontent.com/fm1-rust/fm1-rust/main/docs/usb-dma/README.md>.
- [SKIFF] Skiff releases, note for 2.7.1, 2026-11, <https://github.com/illuminus5/skiff/releases>.
- [TONA] fm1-tona, `hwdsp.rs`, 2026-12-21, <https://raw.githubusercontent.com/domenukk/fm1-tona/main/crates/tona-core/src/hwdsp.rs>.
- [UNBRICKER] M-Unbricker, main, <https://github.com/jvitkauskas/m-unbricker>.

The community wiki at <https://fm1-dev.github.io/wiki/> is dated 2026. Its source is <https://github.com/fm1-dev/wiki>. These tags name its pages:

- [WIKI-AUDIO] Audio Output.
- [WIKI-BOOT] Boot Chain and Bootloaders.
- [WIKI-CTRL] Controls.
- [WIKI-DISP] Display, and Pinout.
- [WIKI-FLASH] Flash Storage.
- [WIKI-HW] Hardware Overview.
- [WIKI-MEM] Memory Map.
- [WIKI-PERF] Performance.
- [WIKI-PWR] Clocks and Power.
- [WIKI-REC] Recovery.
- [WIKI-TEAR] Teardown.
- [WIKI-USB] MIDI and USB.
