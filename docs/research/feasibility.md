# Feasibility

| Field | Value |
| --- | --- |
| Status | Living document |
| Date | 2026-12-23 |
| Applies to | The feature goals of the firmware, against the limits of the FM-1 |

## Abstract

A four-track groovebox with a sampler, drums, and synthesizers has been built on the FM-1 by others. Three insert effects on every track have not, and they are the main risk. This document gives a verdict for each goal with its basis, the arithmetic for processor time, RAM, flash, and USB, and the questions that only a benchmark can answer.

## 1. Scope

This document compares the owner's goals with published evidence. Section 1 of `docs/research/hardware.md` defines the evidence words and "measured". Nobody has reproduced the measured figures.

A calculated figure is arithmetic from sourced figures. The overall confidence is Medium, because the load figures are self-reported.

## 2. Verdicts

- Proven: a firmware documents the feature on this device.
- Likely: no example was found, and the cost looks small (inferred).
- Risky: the evidence points to a limit (inferred).
- Not possible: arithmetic rules it out.

| Goal | Verdict | Basis |
| --- | --- | --- |
| 4 tracks | Proven | Felucca, Loom, SLOOP, MC-1 |
| 6 tracks | Proven, with other features than ours | Skiff, on both cores |
| Sampler from flash with 2 crossfading voices | Proven | X0X, IMA ADPCM at 22.05 kHz |
| The same at 44.1 kHz | Likely | Half the playing time |
| Slices that keep their pitch at another tempo | Likely | Slices are triggered at the new tempo and played at their own speed |
| Record-style speed change | Proven | X0X |
| Time-stretch | Risky | No example found |
| Drum kit with 8 hits, part samples and part synthesis | Proven | X0X's 909 mixes both |
| Several synthesizer engines | Proven | Skiff 14, Ravel 15 |
| Modulation slots per track | Proven | Skiff has 4 per track, Ravel 8, MD-1 32 |
| Any parameter as a modulation target | Likely | Work at control rate. No full example found. |
| Clip automation with a value per step | Proven | Skiff, X0X, Hortator, MC-1 |
| Interpolation between steps | Likely | No example found |
| Per-note level | Proven | Skiff, Loom |
| Per-note pan | Likely | Cheap arithmetic |
| Scenes with a clip per track | Proven | Skiff |
| 3 insert effects per track | Risky | Full firmwares already peak at 76 to 99% of the time of a block |
| Reverb or long delay in an insert slot | Not possible in practice | RAM (Section 4) |
| Shared reverb and delay sends | Likely | Common practice |
| Clean and acid filters | Likely | Small state. X0X and WaveGraph have 303 models. |
| Compressor on every track, multiband EQ, ring modulation | Likely | Small state |
| Threshold gate | Likely | Only a rhythmic gate was found |
| Sidechain | Proven | Ravel, Elixir |
| Master compressor and limiter | Proven | X0X, Ravel, fm1-tona |
| Several projects in flash | Proven | Ravel, Skiff, Loom |
| Saving during playback | Risky | Most firmwares save only when stopped |
| Stereo USB audio | Proven | Many |
| Stereo master plus 4 stereo tracks over USB | Proven | h1 sends a master and 4 stereo stems |
| Useful audio work on the FFT unit | Unknown | Measured as fast. Only a spectrum display was found. |
| Rust | Proven for running, open for this load | `docs/research/rust-toolchain.md` |

## 3. Processor Time

A block of 128 frames at 44,117.6 Hz lasts 2,901 us. At 320 MHz that is about 928,000 cycles on each core, and at 360 MHz about 1,044,000 (calculated).

| Firmware | Load | Basis |
| --- | --- | --- |
| [Skiff](https://raw.githubusercontent.com/illuminus5/skiff/main/DESIGN.md) | About 46% on average. The slowest block takes 2,202 of 2,902 us, which is 76%. | Measured, two cores |
| [X0X](https://raw.githubusercontent.com/charlesvestal/fm1-x0x/main/docs/plans/2026-10-04-dual-core-and-clock.md) | All parts take 83% on one core, 53% on two | Measured, 2026-10 |
| [MC-1](https://raw.githubusercontent.com/dspaudio/mc-1/main/docs/RELEASE_1.2.0.md) | The slowest block takes 69,184 of 69,648 ticks, which is 99% | Measured |
| [SLOOP](https://raw.githubusercontent.com/isod89/sloop-fm1/main/DUALCORE.md) | 31% on one core, 23% on two, for one pattern | Measured, 2026-10-10 |
| [MD-1](https://raw.githubusercontent.com/d0pe1/md-one/main/docs/MEASUREMENTS.md) | 96% on one core, 58.3% with the effects on CPU1 | Measured |
| [fm1-tona](https://raw.githubusercontent.com/domenukk/fm1-tona/main/README.md) | 50% on average, 79% peak | Emulator, one core |

The slowest block decides whether audio drops out, not the average. No published figure shows what three inserts on each of four tracks cost, so the benchmark measures that first.

Firmware that supports a unit with unreliable CPU1 access needs a mode for one core with fewer voices (inferred from Section 9 of `docs/research/hardware.md`).

## 4. RAM

About 464 to 480 KiB is usable, with no external RAM (Section 4.1 of `docs/research/hardware.md`). All sizes below are calculated from delay line lengths, except WaveGraph's, which its README states.

| Reverb | Memory |
| --- | --- |
| [WaveGraph](https://raw.githubusercontent.com/wavegraph-audio/wavegraph/main/wavegraph-fx/README.md), mono | 16.6 KiB |
| Freeverb, stereo, 16-bit at 22.05 kHz | 24.9 KiB |
| [Clouds](https://raw.githubusercontent.com/pichenettes/eurorack/master/clouds/dsp/fx/reverb.h) | 32 KiB |
| Dattorro plate, 16-bit at 22.05 kHz | 32.5 KiB |
| Freeverb, stereo, 16-bit at 44.1 kHz | 49.7 KiB |
| [Rings](https://raw.githubusercontent.com/pichenettes/eurorack/master/rings/dsp/fx/reverb.h) | 64 KiB |

| One second of delay, mono | 44.1 kHz | 22.05 kHz |
| --- | --- | --- |
| 16-bit | 88,200 bytes | 44,100 bytes |
| 8-bit mu-law | 44,100 bytes | 22,050 bytes |
| 4-bit ADPCM | 22,050 bytes | 11,025 bytes |

One reverb of 32 KiB on each of four tracks would take 128 KiB before any other buffer. That is why reverb and delay are shared.

## 5. Flash

### 5.1. Division

fm1-rust places the application and its assets between `0x04000` and `0xDC000`, which is 864 KiB, and takes its storage partition from the top of that range. The owner's starting point is about 240 KiB for samples, which leaves 624 KiB for code, tables, and projects (calculated).

Code size is a risk of its own. MC-1's image is 503,980 bytes and SLOOP's is 576,564 bytes [RAM-SLOOP]. fm1-tona reports 691,514 bytes of text, which is 675 KiB and more than the 624 KiB above.

### 5.2. Sample Time

All codecs are mono. The rates and times are calculated.

| Codec | Bits per sample | Seconds in 240 KiB at 22.05 kHz | Seconds in 240 KiB at 44.1 kHz | Random access |
| --- | --- | --- | --- | --- |
| IMA ADPCM, 4-bit, 256-byte blocks | 4.06 | 22 | 11 | Any block of 505 samples |
| QOA | 3.24 | 27 | 14 | Any frame of 5,120 samples |
| ADPCM, 3-bit, 192-byte blocks | 3.04 | 29 | 15 | Any block of 505 samples |
| ADPCM, 2-bit | 2.03 | 44 | 22 | Any block |

IMA ADPCM is the safe choice, because X0X proves it on this device and a saved decoder state per slice gives an exact start (web, Medium). Rust decoders for it exist, and none was found for the 2-bit and 3-bit forms. No comparison of the codecs on drum breaks was found, so this project made one and wrote a 3-bit decoder (OD-64 in Section 3 of `docs/design/architecture.md`).

"Streaming" here means that the decoder reads compressed data through the memory-mapped flash. No firmware was found that copies samples to RAM by DMA.

### 5.3. Writing While Playing

Erasing a 4 KiB sector takes 17 to 18 ms with interrupts off, and a block lasts 2.9 ms, so a plain erase is heard as a gap. The [wiki](https://fm1-dev.github.io/wiki/Flash-Storage.html) reports three findings (web, Medium):

- Slicing the erase kept interrupts off for at most about 1.0 ms and removed audio underruns. USB recording still had 634 breaks.
- Sliced erase was not tested on the newer flash chip.
- One run on two cores rendered through about 2,500 sector erases with no underrun.

Saving when stopped avoids all of this.

## 6. USB Audio

One packet per millisecond holds at most 1,023 bytes. At 44,117.6 Hz a packet has up to 46 frames, and each 16-bit channel takes 2 bytes per frame (calculated):

| Channels | Content | Largest packet | Fits |
| --- | --- | --- | --- |
| 2 | Stereo master | 184 bytes | Yes |
| 10 | Stereo master and 4 stereo tracks | 920 bytes | Yes |
| 8 | Stereo master and 6 mono tracks | 736 bytes | Yes |
| 14 | Stereo master and 6 stereo tracks | 1,288 bytes | No |

fm1-rust supports stereo only, so 10 channels need new driver code. Windows may refuse 10 channels, and the Raspberry Pi 2 has not been tried. The wiki reports that resampling to the host's clock at 8 channels cost over 20 points of processor load.

## 7. FFT Unit

A real FFT of 1,024 points takes about 40 us, which is 1.4% of a block (calculated from Section 3 of `docs/research/hardware.md`). That speed is enough to justify a test for time-stretch or spectral effects.

No firmware was found that uses it for audio, so that use is an experiment. Its fixed-point format, its wrap on overflow, and the lock between the cores all add work.

## 8. Conflicts Between Sources

| Topic | Conflict | Handling |
| --- | --- | --- |
| Break streaming | Found by one report, not by the other | X0X does it |
| Use of the FFT unit | The wiki suggests that no firmware uses it. fm1-tona does, for display. | Display use only |
| fm1-tona's image | 691,514 bytes, more than fm1-base's slot of 581,564 | Its own linker layout explains it (inferred) |
| Channels of fm1-base | 2, 4, or 8 in its README, 4 to 10 in the wiki | 10 is taken from h1, whose README documents it |
| Channels of h1 | Web research called channels 3 to 10 dry stems. The README describes three stems by layer instrument and a pair with the rest. | The README wins. The bandwidth is the same. |
| Usable RAM | 464 KiB in h1, up to 480 KiB with fm1-rust | Two layouts. The design uses the lower figure. |
| Number of voices in fm1-tona | 1 to 2 or 1 to 3 per engine | Not used |

## 9. Open Questions

1. What do three inserts on each of 4 tracks cost?
2. How do the two cores share the load, and does this unit run both reliably at 320 and at 360 MHz?
3. How large does a Rust image with these features become?
4. How do IMA ADPCM and QOA compare on breaks, in quality and in cycles?
5. How many modulator slots per track fit?
6. Can the unit send 10 channels while it plays, and can the Raspberry Pi 2 record them?
7. Can the FFT unit help a time-stretch?

## 10. References

The tables and the text link their sources, which were all read on 2026-12-22. Two entries complete them:

- [RAM-SLOOP] SLOOP, `RAM.md`, main, <https://raw.githubusercontent.com/isod89/sloop-fm1/main/RAM.md>. MC-1's size is in its release notes, linked in Section 3.
- Dattorro and Freeverb delay lengths come from third-party copies, <https://raw.githubusercontent.com/ValleyAudio/ValleyRackFree/main/src/Plateau/Dattorro.hpp> and <https://raw.githubusercontent.com/sinshu/freeverb/main/Components/tuning.h>. The original paper was not read.
