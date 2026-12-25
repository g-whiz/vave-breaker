# Clock Switch and Status Message

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-24 |
| Applies to | The clock switch and the status message in `vave-firmware`, and their emulator tests |

## Abstract

The V15 bootloader starts the firmware at 360 MHz. M-Bootloader 3.1, which the unit has, does the same according to its source code. The firmware may run only at 320 MHz. This document specifies how the firmware switches the clock at start-up, how it checks the result, and what it does when the check fails. It also specifies a status message that tells a host the clock, the battery count, the supply flags, and the uptime.

## 1. Introduction

Everything in this document is a proposal, except where it cites an owner decision. SAFE-13 in Section 4 of `docs/design/device-access.md` requires the switch. The status message meets the owner decision OD-35 in the form that PROP-17 proposes (Sections 3 and 5 of `docs/design/architecture.md`). Both parts lie outside the recovery core, so they do not change the core hash.

## 2. Terminology

- glue, service interrupt, P33: As in Section 2 of `docs/design/recovery-core.md`.
- main PLL, second PLL: The phase-locked loops (PLLs) of 480 MHz and 540 MHz. USB and audio also use the main PLL.
- V15 state, V16 state: The clock registers as the V15 or the V16 bootloader leaves them (Section 3.1).
- named bits, reserved bits: The bits of a clock register that a source describes, and all others.
- clock record: What the switch writes into RAM about the last start that reached it (Section 3.6).
- supply flags: Three bits in P33 that describe the 5 V input and the charger inside the chip.

## 3. Clock Switch

### 3.1. Target

The target is the V16 state, because V16 units start their firmware in it. Another project measured both states on one FM-1 [MBOOT-STOCK]. Only the value of `0x1000C` comes from felucca-bsp [BSP-CLOCK].

| Register | V15 state, 360 MHz | V16 state, 320 MHz |
| --- | --- | --- |
| `0x10014`, low byte: source of the system clock | `0x06`, 2/3 of the second PLL | `0x02`, 2/3 of the main PLL |
| `0x119A8`, `0x119AC`: second PLL | `0x0940022B`, `0x0750310C` | 0, 0 |
| `0x119A0`, `0x119A4`: main PLL | `0x45400203`, `0x3F503026` | The same |
| `0x10008`: bus dividers | `0x00010200` | The same |
| `0x1000C`: bit 8 selects the PLL path, or the crystal when it is 0 | `0x1C1` | The same |

The main PLL already runs in the V15 state, so the switch starts no PLL and waits for none to lock. The bus clocks fall by 11%, from 180 to 160 MHz and from 60 to 53.3 MHz, so the flash gets slower and not faster. V16 also lowers the chip-select-high field of the flash controller from 9 to 8 [MBOOT-STOCK]. The switch leaves it at 9, which only makes the flash wait longer (inferred).

`0x11978` and `0x119DC` also read differently under the two bootloaders, and the source does not explain them [MBOOT-STOCK]. The switch leaves both alone, because no source says what they do.

M-Bootloader 3.1 is a third bootloader that this firmware supports, and the unit has it. According to its source code and specification, it always sets up 360 MHz with the values of the V15 state and keeps the reserved bits [MBOOT-CODE] [MBOOT-SPEC]. It therefore hands over the V15 state apart from reserved bits, and the result of the switch on the unit agrees (inferred, Section 2.3 of `docs/research/hardware.md`). The check of Section 3.2 and the measurement of Section 3.4 cover a difference. Section 4.6 of `docs/research/device-safety.md` names a dump of version 2.3. For version 1.2, felucca-bsp reports the V16 state [BSP-CLOCK].

The switch does not touch voltages. Both bootloaders hand over 1.26 V for the core and 1.40 V for the domain that feeds it [MBOOT-STOCK]. `Board::from_reset()` raises both afterwards [BSP-POWER].

### 3.2. Place and Guard

The code goes into `crates/vave-firmware/src/clock.rs`, which joins the dependency list `scripts/recovery-dependencies.txt`. The glue calls it directly after `start` of the recovery core returns, before `Board::from_reset()` and before the code that makes a start of a test build fail. The watchdog and the failed-boot counter then work, TIMER4 counts the crystal, interrupts are masked, and no peripheral runs.

The code first compares every register of Section 3.1 with the table. Only named bits count, because a bootloader may leave the reserved bits in any state:

| Register | Bits that count | Source |
| --- | --- | --- |
| `0x10008` | 8 to 10, 16, and 17 | The two divider fields of [MBOOT-SPEC], step 5 |
| `0x1000C` | 6, 7, and 8, which must be 1, and 1, which must be 0 | [MBOOT-SPEC], steps 1 and 5. It says to leave bits 4 and 5 as found. |
| `0x10014` | 0 to 7 | [MBOOT-SPEC], step 2 |
| `0x119A0`, `0x119A4` | All | [MBOOT-SPEC], step 3, which writes both words whole |
| `0x119A8` | 0 to 10, and 22 to 27 | [MBOOT-SPEC], step 4 |
| `0x119AC` | 0 to 18, and 20 to 26 | [MBOOT-SPEC], step 4 |

The code of M-Bootloader changes the same bits [MBOOT-CODE]. fm1-rust ignores bits 27 to 31 of `0x119A4` in its own check [BSP-AUDIO]. This check does not, because all three bootloaders write or show the whole word. Bit 3 of `0x10008` takes part in the start of CPU1 [ISA-CPU1]. It sets no clock, so it does not count.

| Registers | Action |
| --- | --- |
| V15 state | Switch (Section 3.3), then check (Section 3.4) |
| V16 state | Write nothing, then check |
| Anything else | Write nothing, and stop |

Both known states are accepted, because a soft reset may leave the 320 MHz state for the next start (Section 3.5). Any other state ends in download mode after three starts.

To stop means to loop in RAM with interrupts masked. Nothing then feeds the watchdog, which resets the chip after 8 s. After three such starts, about 24 s, the recovery core enters download mode with reason 2.

The build stops because SAFE-13 forbids running at another clock, and a build that went on would break the rule unnoticed. As a result, even a release build does not start under a bootloader that sets other values. No message names the cause, because USB has not started. The clock record names it (Section 3.6).

### 3.3. Steps

The steps follow the pattern with which felucca-bsp changes the clock, which was tried on one FM-1 for 396 MHz [BSP-CLOCK] [WIKI-PWR]. No source shows an application that goes from 360 to 320 MHz, but this switch has worked on the unit (Section 2.3 of `docs/research/hardware.md`). The code is written from the register facts and copies no code.

1. Clear bit 8 of `0x1000C`, so that the system clock comes from the crystal. Run `csync`. Wait 20 us.
2. Set the low byte of `0x10014` to `0x02`, and keep the other bits.
3. Set bit 8 of `0x1000C`. Run `csync`. Wait 20 us.
4. Clear the named bits of `0x119A8`, and then those of `0x119AC`. In the V15 state, both registers then hold 0.

Every write keeps the reserved bits of its register.

The code runs `csync` after each write, also in steps 2 and 4. It then reads the register back before the next write, and stops if the value is wrong. Without this, a lost write in step 2 would put the processor on a PLL that step 4 then stops. felucca-bsp also sets bits 6 and 7 of `0x1000C`, which the guard has already found set.

The code of Sections 3.3 and 3.4 runs from RAM, because the clock of the flash changes under it. It calls no function in flash and reads no constant from there. Its section has a name that starts with `.data`, so the linker script and the start-up code of fm1-rust place it in RAM [BSP-LD]. The waits use TIMER4, which counts the 24 MHz crystal at any system clock. Each wait has a limit on its number of polls that never cuts it short, as in the recovery core, and the code stops when it reaches the limit.

### 3.4. Check

The named bits of all registers of Section 3.1 must read as the V16 state. The code then measures the speed, because registers alone do not prove a clock:

1. Time 1,024 passes of a loop with 16 dependent additions, and 1,024 passes of the same loop with 48. Do both twice, and keep the second results.
2. Subtract the first time from the second. The loop itself cancels out, and 32,768 additions remain. Both loops start at a multiple of 32 bytes, and their lengths differ by a multiple of 32, so that the fetch of their branches costs the same (inferred).

An addition takes one cycle on an FM-1 [ISA-PROBE]. The expected ticks of TIMER4 are therefore 2,458 at 320 MHz, against 2,185 at 360 MHz (calculated). The code accepts a difference of 4% and otherwise stops. One extra cycle in each pass of only one loop would shift the result by 3.1%. The results on the unit, 2,456 to 2,458 ticks, show no such shift (Section 2.3 of `docs/research/hardware.md`). At 360 MHz the result is 11% away, so the check still tells the two clocks apart (calculated). It does not use the figures of felucca-bsp for a loop of one instruction, 51.43 passes per us at 360 MHz and 45.71 at 320 MHz [BSP-CLOCK]. They mean 7 cycles for each pass (calculated), but the source does not name the instruction, and pi32v2-isa measured 7.5 to 10 cycles for a taken branch [ISA-LLVM]. A correct clock could therefore miss the tolerance.

The emulator runs at a fixed rate, whatever the registers say. The expected ticks are therefore one word in the image, at `0x02000310`. The parameters of the recovery core end at `0x0200030C` and the core starts at `0x02000400`, so the word belongs to neither. The names of the features follow at `0x02000320` (Section 5.1 of `docs/design/flash-gate.md`). The code reads it before the switch. These rules keep the check strict on the unit:

- The source holds only the value 2,458, and no Cargo feature changes it. The tolerance is a constant in the code.
- The block check (Section 11.2 of `docs/design/recovery-core.md`) and the build gate fail if the word in an image or a package differs from 2,458.
- Only the runner writes another value, 786,432 divided by the emulated clock in MHz, and only into its own copy after that check.

### 3.5. Resets

A soft reset keeps the PLL settings [BSP-CLOCK], and P33 keeps its settings too [MBOOT-STOCK]. The bootloader runs after every reset. If it then hands over the V15 state, the firmware switches again. If it hands over the V16 state, there is nothing to switch. A mixture of both stops the build.

The recovery core does not restore 360 MHz before it enters download mode. A unit with the V16 bootloader reached download mode from the running V16 firmware [MBOOT-STOCK]. The unit also reached it from this firmware at 320 MHz (Section 4.9 of `docs/research/device-safety.md`).

### 3.6. Clock Record

The switch tells how it ended in 12 words of RAM at `0x01C7F080..0x01C7F0B0`. All words are little-endian:

| Offset | Content |
| --- | --- |
| `0x00` | Marker, the bytes `VBCK` |
| `0x04` | Version of the layout, 1 |
| `0x08` | Result |
| `0x0C` | Measured ticks, or 0 if the code did not get to the measurement |
| `0x10` to `0x28` | `0x10008`, `0x1000C`, `0x10014`, `0x119A0`, `0x119A4`, `0x119A8`, and `0x119AC`, as this start found them, with all their bits |
| `0x2C` | Check word |

| Result | Meaning |
| --- | --- |
| `0x01`, `0x02` | The firmware runs, and it switched the clock, or found the V16 state |
| `0x03` | The switch began and did not end, so the processor stopped in it |
| `0x10` | The registers match neither state |
| `0x20` to `0x24` | The first to the fifth write of Section 3.3 did not read back |
| `0x30`, `0x31` | The crystal counter stood still in the first or the second wait |
| `0x40` | The registers after the switch are not the V16 state |
| `0x50` | The measured ticks are outside the tolerance |

The check word starts as `0x5AA5C33C`. For each of the 11 words before it, in order, the check word is combined with that word by exclusive or, multiplied by `0x9E3779B1` modulo 2^32, and then combined by exclusive or with itself shifted right by 15 bits. The boot record uses the same function.

The code writes the record with the result `0x03` before it changes anything, and again at the end. After three refused starts the recovery core enters download mode without running the switch, so the record of the third start remains. A normal start leaves its record too, so its ticks can be read later.

The address is chosen for these reasons:

- `0x01C7F000..0x01C7F800` kept every sampled word over a core reset, the entry into download mode, and the upload of a program that reads RAM. This was measured on one FM-1 with M-Bootloader 1.2 [ISA-APP]. On this unit, with M-Bootloader 3.1, the first 268 bytes kept their contents over a restart into V15 and a second entry into download mode (Section 4.7 of `docs/research/device-safety.md`).
- The boot record ends at `0x01C7F014`, and the test build keeps its own record at `0x01C7F100..0x01C7F10C` (Sections 6 and 10 of `docs/design/recovery-core.md`).
- The linker assigns no RAM from `0x01C7C000` upwards [BSP-LD]. The request for download mode and the data that M-Bootloader keeps start at `0x01C7FD80` [MBOOT-SPEC].
- M-Bootloader works in `0x01C02000..0x01C0A800`. It unpacks its second stage and staged updates from `0x01C0A800`, and the images that it links there end by `0x01C16800` [MBOOT-SPEC] [MBOOT-MAKE]. The two slots of the flash loader end at `0x01C30000`.

A host tool reads the record in download mode with `run-ram --read` of M-Flasher. This command needs a small program in RAM that answers it [MFLASH-USE]. That program is the RAM reader. Section 10 of `docs/design/flash-gate.md` specifies it and its address, which leaves the record alone. `vave-unit records` decodes the record (Section 9 of that document).

RAM may lose its contents when the unit is switched off, so the record is read before anyone restarts the unit or switches it off. A restart also runs the switch again and replaces the record.

If the address holds no valid record, the cause is unknown. This does not mean that the start never reached the switch, because the RAM may have lost the record.

## 4. Status Message

### 4.1. Format

The request is `F0 7D 56 42 03 F7`, and all builds answer it. The answer has 16 bytes, `F0 7D 56 42 04 vv kk mh ml bh bl ss uh um ul F7`. No other message uses the commands `03` and `04`.

| Byte | Content |
| --- | --- |
| `vv` | Version of the message, 1 |
| `kk` | 1 if the firmware switched the clock, 2 if it found the V16 state. After any other result the firmware does not run. |
| `mh`, `ml` | Measured clock in units of 0.1 MHz, high 7 bits first: 7,864,320 divided by the measured ticks, rounded, at most 16,383. The ticks are a whole number, so a clock near 320 MHz shows as 3,202 for 2,456 ticks, 3,201 for 2,457, or 3,199 for 2,458, and never as 3,200 (calculated). |
| `bh`, `bl` | Last battery count, 0 to 1,023, high 3 bits and then low 7 bits. `7F 7F` means no reading. |
| `ss` | Bit 0: 5 V present. Bit 1: charger enabled. Bit 2: charge full. Bit 6: the flags were read. If they were not, the byte is 0. |
| `uh`, `um`, `ul` | Seconds since the main loop started, high 7 bits first, at most 2,097,151 |

### 4.2. Source of the Values

`Controls::enable_battery` of `fm1` samples PB1 through the ADC without driving the pin, and `Scan::battery_raw` returns the latest 10-bit count. It returns nothing before the first sample and after a missed one, and 0 is a valid count [BSP-PANEL]. The ADC is not behind P33, so the count does not affect the watchdog. `fm1` takes a sample only while it scans the key matrix. The main loop calls `Controls::scan` every 1 ms, and a sweep has 11 calls. At the end of a sweep, `fm1` starts a sample only if at least 100 ms have passed since the last one [BSP-PANEL]. The first such end comes after ten sweeps, so a new count arrives about every 110 ms (calculated). `fm1` recommends a call every 100 us, but the firmware does not use the keys yet.

`Power::supply_status` of `fm1` reads the flags from P33 registers `0xA1`, `0x1A`, and `0x19`. It writes none of them and drives no pin [BSP-POWER]. A separate charger on the board may work independently of them, so the answer passes them on as raw bits, and no flag proves that the battery charges. The feed of the watchdog uses the same bridge, and `tick` puts it off for 1 ms while a transfer is open (Section 5.3 of `docs/design/recovery-core.md`). The main loop reads the flags every 500 ms, the interval of fm1-base [BASE], and never because of a request. A host that sends many requests therefore cannot keep the bridge busy.

Stock V13 reads another candidate, bit 1 of `0x51004`, and drives GPIO 149 around the reading. The meaning of both is a guess [WIKI-PWR]. The answer leaves the bit out, because SAFE-9 forbids writing what no source describes.

### 4.3. Handling

The code goes into `crates/vave-firmware/src/status.rs`, which is on the dependency list because the service interrupt uses its buffer. The main loop finds the request in the queue of received packets, builds the answer from the last values, and puts it into a buffer for one message. While the buffer is full, it drops further requests. The interrupt may send the waiting answer at any moment, so the main loop never changes it. The service interrupt owns the USB device and sends the answer. It sends the answer of the recovery core first and never mixes two messages. It empties the buffer when the USB driver has accepted all six packets. It also empties the buffer when the connection to the host ends or changes, so that a new host does not get an answer that another one asked for. One case is accepted: if the connection changes while the main loop stores an answer, the new host can get that answer. It is whole, but it is old.

A host that stays connected and does not read its MIDI input can still find up to two old answers later, one in the USB unit and one in the buffer. A host tool therefore reads its input empty before it sends a request.

## 5. Checks

### 5.1. Emulator Scenarios

The scenarios join those of `just check-device-recovery`. The runner sets the V15 state at power-on and after each reset, unless a scenario says otherwise. It also does so for the tone check and the silence check.

| Scenario | Expected result |
| --- | --- |
| V15 state | Exactly the writes of Section 3.3 in their order, the V16 state, a normal start, `kk` 1, and result `0x01` with the measured ticks |
| V16 state, at power-on and after a watchdog reset | No write to a clock register by the switch, a normal start, `kk` 2, and result `0x02` |
| V15 state and V16 state with all reserved bits changed, apart from bit 3 of `0x10008` and the audio field of `0x10014` | As above, and every reserved bit is kept |
| V15 state and V16 state with one named bit changed, one run for each bit | No write by the switch, and result `0x10` with the registers of the start. The run ends 50 ms after the start. |
| V15 state with a named bit changed, one run for each register, and V16 state with one register of the second PLL as in the V15 state | No write by the switch, three watchdog resets, then download mode with reason 2, and result `0x10` with the registers of the start |
| At every start, one write of Section 3.3 lost (one run for each write), or TIMER4 or the processor stopped at the first or the second write to `0x1000C` | No later write by the switch, the same end, and the result that names the step |
| Bus dividers that change with the last write | The same end, and result `0x40` |
| Image with 2,458 expected ticks at 320 MHz, and at 360 MHz | Normal start with a measured clock from 3,198 to 3,201, and the same end as above with result `0x50` |
| Expected ticks that are 3.9% and 4.1% away from the measured ones, in both directions | Normal start, and the same end as above |
| V16 state with expected ticks that are 4.1% away | The same end, with no write by the switch |
| `7D` message after the switch | Download mode with reason 1, and still the V16 state |
| Status request whole, with realtime bytes inside, and between two keep-alive messages | One whole answer to each message |
| Two status requests and then a keep-alive message, while the host does not read | When the host reads again: the first status, the answer of the core, the second status |
| Three status requests with other battery counts, while the host does not read | When it reads again: the first two answers, unchanged |
| Host that disconnects while a status waits | No answer after it connects again, until it asks |
| 100 status requests in a row | No reset, only whole answers, and from 5 to 30 of them, because the others are dropped |
| 100 status requests in 10 s | The supply flags are read 19 to 21 times |
| Test command `13` behind 20 status requests | Watchdog reset, so no packet was lost |
| Status requests every 100 ms and no keep-alive message for `keep_alive_s` | Download mode with reason 3 at the normal time, because a status request does not restart that timer |
| Status 200 s after the start | The seconds, across a wrap of TIMER4 |
| Battery counts 0, 127, 128, 564, 565, and 1,023, and each supply flag alone | The count and the flag |
| ADC that never finishes, from the start or later, and a bridge that is busy for 1 s | `7F 7F` until the ADC works again, and `ss` 0 |
| Messages that differ from the request in one byte or in length | No answer |

From the first write of the switch to the `csync` after the last one, the runner executes one instruction at a time. It fails if the program counter is outside RAM, if interrupts are enabled, or if the image reads flash. It also fails if no `csync` runs between two writes, or if less than 20 us pass after a write to `0x1000C`. `check-device-clock-code` checks the linked images. It fails if the function of the switch is not in RAM, or if it calls another one, jumps to another one, or jumps to an address in a register. It also fails if the two timing loops do not start at a multiple of 32 bytes, or if they hold anything but 16 and 48 additions.

The emulator takes only whole SysEx messages and splits them in one way. Host tests of `vave-recovery` cover the other ways, but only for the reader of the messages and not for the main loop that uses it. The emulated host also cannot start a new connection without ending the last one first. A host test of `vave-recovery` covers the decision for that case.

### 5.2. Allowed Writes

This is the clock and power check of Section 8.1 of `docs/design/device-access.md`. In every run, also of the tone check and the silence check, the bus of the runner judges the writes to `0x10000..0x10020`, `0x11900..0x11A00`, `0x40200`, and P33. The runner fails on a write that is not in this table, on a write of less than a word, and on a write of the switch that is out of order, and a new entry needs a source. Before the switch has ended, it accepts only the writes of the switch and of the recovery core:

| Register | Allowed change | Written by |
| --- | --- | --- |
| `0x1000C`, `0x10014`, `0x119A8`, `0x119AC` | Section 3.3 | Clock switch |
| `0x10014`, `0x10010`, `0x11900` | Clear bits 8 to 11, bits 0 and 1, and bit 14 | `fm1`: audio [BSP-AUDIO], USB [BSP-USB], ADC [BSP-PANEL] |
| `0x10000`, and P33 `0x17`, `0x80`, `0xA0` | Sections 5 and 8 of `docs/design/recovery-core.md` | Recovery core |
| P33 `0x00`, `0x01`, `0x02`, `0x05` to `0x09`, `0x16`, `0x74` | The values in `set_up_supplies`. `0x06` and `0x09` rise by one step at a time, to at most 7 and 15. | `fm1`, supplies [BSP-POWER] |

### 5.3. What Only the Unit Shows

- Whether M-Bootloader on this unit leaves the V15 state, and whether the chip survives the switch and then runs at 320 MHz.
- Whether RAM keeps the clock record on this unit over a watchdog reset.
- Whether the additions of the check take one cycle each in this place in RAM. No emulator check fails if the first of the two rounds is kept.
- The highest 7 bits of the uptime, which change only after 16,384 s, about 4.6 hours (calculated).
- Whether the flash is read without errors at the new clock, and whether the bootloader and the ROM start correctly after a reset at 320 MHz.

The first bootstrap session answered the first point, where the state that M-Bootloader leaves is inferred. It also answered the part of the last point about starts after a reset, for the resets that it made. The boot record survived a watchdog reset, and the clock record was not compared. Section 2.3 of `docs/research/hardware.md` and Section 4.9 of `docs/research/device-safety.md` hold the results.

## 6. Open Questions

1. Answered: the ROM reaches download mode after a reset at 320 MHz on this unit (Section 4.9 of `docs/research/device-safety.md`).
2. Which state does M-Bootloader leave after a soft reset at 320 MHz? The value `kk` after a watchdog reset shows it. The recorded results do not say which kind of reset came before each value.
3. What do the battery count and the supply flags show, and does a flag tell that the unit charges? Section 8 of `docs/research/hardware.md` has the first counts of this unit. A comparison with the 5 V on and off answers it (question 12 in Section 11 of `docs/research/hardware.md`).
4. Does the owner accept that a build stops at an unknown clock, the tolerance of 4%, and the message format?

## 7. Security Considerations

The threat is a faulty build, and physical access is out of scope. Any host on the USB cable can read the status, which holds no identifier of the unit. Requests are untrusted input, so the reader stores at most six bytes and compares them with one fixed message. `clock.rs` contains unsafe code for registers and for the code in RAM. The remaining risk is a switch that stops the processor for good. The watchdog covers it only while P33 works, and otherwise the recovery dongle and a person at the power switch are needed.

## 8. Operational Considerations

Neither part has a Cargo feature, and both run on `pi32v2-none`. If the unit enters download mode with reason 2 about 25 s after its first start, the clock check may have stopped the build. The agent then tells the owner, reads the clock record before anyone restarts the unit or switches it off, and does not flash the build again. If the battery count stays at `7F 7F`, the owner confirms the charge before a flash.

## 9. References

All pages were read on 2026-12-22. The fm1-rust files are at d498a7d, <https://github.com/fm1-rust/fm1-rust>, and the pi32v2-isa files at 705af5e, <https://github.com/jvitkauskas/pi32v2-isa>. No source describes the unit itself. Section 2.3 of `docs/research/hardware.md` holds what this project measured there.

- [BASE] fm1-base, `device/main_fm1.c`, <https://github.com/charlesvestal/fm1-base>.
- [BSP-AUDIO], [BSP-USB] fm1-rust, `fm1/src/audio.rs`, and `fm1/src/usb_midi/controller.rs`.
- [BSP-CLOCK] felucca-bsp, `chip/fm1_clock.h`, at c72d40e, <https://github.com/hugelton/felucca-bsp>.
- [BSP-LD] fm1-rust, `fm1/runtime/fm1.ld` and `fm1/runtime/crt0.S`.
- [BSP-PANEL] fm1-rust, `fm1/src/panel/controls.rs` and `fm1/src/panel/state.rs`.
- [BSP-POWER] fm1-rust, `fm1/src/power.rs`.
- [ISA-LLVM], [ISA-PROBE] pi32v2-isa, `docs/LLVM.md`, and `hw/fm1-2026-11-15-excprobe/README.md`, group 7.
- [ISA-APP], [ISA-CPU1] pi32v2-isa, `hw/fm1-2026-10-24-app/README.md`, and `docs/CPU1.md`.
- [MBOOT-CODE], [MBOOT-MAKE], [MBOOT-SPEC] M-Bootloader 3.1 at 6e6aeaa, `rust/src/platform.rs` (`hal_clock_a`), `Makefile`, and `docs/SPEC.md`, Sections 2 to 6 (3.2 for the clock), <https://github.com/jvitkauskas/m-bootloader>.
- [MBOOT-STOCK] M-Bootloader, `docs/STOCK-V15-V16.md`, <https://github.com/jvitkauskas/m-bootloader>.
- [MFLASH-USE] M-Flasher, `docs/usage.md`, <https://github.com/jvitkauskas/m-flasher>.
- [WIKI-PWR] FM-1 wiki, `docs/Clocks-and-Power.md`, <https://github.com/fm1-dev/wiki>.
