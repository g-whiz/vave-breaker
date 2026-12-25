# Device Safety

| Field | Value |
| --- | --- |
| Status | Living document |
| Date | 2026-12-24 |
| Applies to | Every action that reads, writes, or restarts an FM-1 |

## Abstract

This document records what published sources say about updating, backing up, and recovering an FM-1, and how units have failed. It also holds the results of this project's first backups, first flash writes, first programs in RAM, and first firmware on the unit. A unit can recover from a broken application as long as it can reach the download mode of its mask ROM. Damage to the boot area or to the unit's own data can be permanent.

## 1. Scope

This document states facts and their sources. `docs/design/device-access.md` states what an agent may do.

This project has backed up one unit (Section 4.5) and installed M-Bootloader on it (Section 4.6). It has started two programs in the RAM of the unit (Sections 4.7 and 4.8), and it has flashed a test build of its own firmware (Section 4.9). It has not had to recover a unit from a broken application. Section 1 of `docs/research/hardware.md` explains the evidence words and the confidence levels.

## 2. How the Unit Starts

1. The mask ROM runs first. It is part of the chip and not of the flash. It listens for a USB key signal on the USB data lines at power-on, and it can enter download mode ([WIKI-REC], High).
2. The bootloader in the boot area, `0x00000..0x04000`, runs next. The stock V15 bootloader checks only the file table and not the application, so it starts a corrupt application ([WIKI-BOOT], High). This unit now has M-Bootloader there instead, which checks the application first ([MBOOT], High).
3. The application runs. The unit has one application area and no automatic rollback (inferred from the flash layout, Medium).

In download mode, a host sees a USB storage device with the identifier `4c4a:8057`. Tools then read and write the flash through a loader that they upload to RAM.

| USB identifier | State | Source | Confidence |
| --- | --- | --- | --- |
| `4c4a:c755` | Factory firmware | [LINUX-UPDATE], and this unit with V15 | High |
| `1209:0001` | h1, and any other firmware that keeps the default of felucca-bsp | [H1] | High |
| `4d4a:4155` | M-VAVE's update loader | [WIKI-UPDATE] | Medium |
| `1209:0002` | Update loader of the Felucca family | [WIKI-UPDATE] | Medium |
| `4c4a:8057` | Download mode of the mask ROM | [WIKI-REC], and this unit | High |

## 3. Flash Regions at Risk

| Region | Why it matters | If lost |
| --- | --- | --- |
| `0x00000..0x04000`, boot area | Holds the bootloader and the chip key | The unit does not start. A USB key is expected to help, and no repaired unit was found. |
| `0xE8000..0xEA000`, radio calibration, Bluetooth address, and pairing | One calibration record is measured per unit. The stock Bluetooth uses it. The newer Bluetooth code of fm1-base does not [WIKI-FLASH]. | Only a backup of the same unit restores it. What stock firmware does without it is unknown. |
| `0xFF000..0x100000`, `key_mac` | Unit data | Only a backup of the same unit restores it |

Section 4.2 of `docs/research/hardware.md` gives the whole layout. The author of fm1-base warns that firmware with large sample banks has probably already overwritten the sectors at `0xE8000` and `0xE9000` on some units [WIKI-FLASH]. This unit has run community firmware too. Both sectors hold data, but whether it is the original data is unknown.

felucca-bsp protects none of these regions unconditionally. The application that uses it defines the writable ranges, and only the check against the size of the chip always applies. Its default ranges include `0xE7000..0xFC000`, so they allow writes over the calibration and Bluetooth sectors ([BSP] `chip/fm1_flash_policy.h`, code, High).

The storage interface of fm1-rust is bounded and ends at `0xDC000`. The low-level routine below it takes any address ([RUST-BSP] `fm1/src/storage/`, code, High).

## 4. Ways to Update the Application

### 4.1. Update Through the Running Firmware

The host sends the SysEx message `F0 22 24 35 7F F7`. The running application stages an update loader in flash, writes an update record, and resets. A separate loader then runs from RAM and installs the package ([BSP] `chip/ota.c`, code, High).

The path writes flash outside the application area, in ranges that depend on the firmware:

- Felucca-type firmware erases `0xE0000..0xE5000`, stages the loader there, and writes the record at `0xE4F00`. The message alone causes the erase. If no host answers, the failed update ends with erasing the same sectors ([BSP] `chip/ota.c`, code, High).
- Felucca's loader may write `0xE0000..0xFC000`. At its end it clears whatever looks like an update record in the last 256 bytes of a sector there, and it erases the sector if clearing fails. A stale record at `0xE8F00` would therefore put the calibration sector at risk ([BSP] `loader/ldr_range.h`, `loader/ldr_core.c`, code, High).
- Stock V15 stages the loader so that it ends at `0xE7F00`, beside the calibration sector. A package that listed its `VM` record as zero made V15 write up to `0xEA000`, over the Bluetooth sector ([WIKI-UPDATE], High).
- M-VAVE's own loader also rewrites the boot area. Felucca's does not [WIKI-UPDATE].

Other facts about this path:

- It needs a running application that answers, so it does not repair an application that hangs [OPEN-20].
- An interrupted update may stay in the loader, and a second run then resumes it. This is not certain. Loaders that write in address order leave almost the whole write unprotected, and a cut can leave no USB at all. Only a USB key helps then [WIKI-UPDATE].
- A package has a CRC, and no signature check was seen. A CRC finds damage and does not prove who made the package (inferred from [OPEN] `sdk/Package.cs`, Medium).

The update service shares its frame, which starts with `F0 00 32`, with other commands. On some stock versions command `0x21` erases a flash sector with no check. It differs from the read command `0x23` by one bit, and the checksum does not cover the command ([MBOOT], High).

### 4.2. Update Through Download Mode

These ways to enter download mode are documented:

| Way | Needs | Evidence |
| --- | --- | --- |
| The `7D` message, SysEx `F0 22 24 35 7D F7` | A running application that handles the message | Code of felucca-bsp and fm1-base. Stock V15 on this unit also obeys it (Section 4.5). Not confirmed for the h1 release, because the base version that it pins could not be read. |
| Hold REC at power-on, on firmware built on fm1-base such as h1 | An application that starts far enough to read the button | Code of fm1-base |
| Hold OCT- and OCT+ for 5 s | A running firmware of the Felucca family | [WIKI-REC] |
| Hold REC at power-on, with M-Bootloader installed | M-Bootloader in the boot area | [WIKI-REC], and this unit (Section 4.6) |
| Repeated failed starts | A firmware with a watchdog and a boot guard. In fm1-base, two failed starts give a safe mode with USB on, and four give download mode. | Code of fm1-base, `device/bootguard.h`. The base version that h1 uses was not read. |
| USB key `0x16EF` at power-on | A dongle, or a second FM-1 with M-Unbricker | [WIKI-REC] |

Entering download mode through a running firmware can change flash first. fm1-base reads REC only after most of its start-up. Before that it may finish an interrupted restore, erase `0xE0000..0xE5000` when that range is not blank, store a crash record, and run the start code of the application ([BASE] `device/main_fm1.c`, code, High). h1 turns the crash history on ([H1] `app/fm1.toml`, code, High). A unit that hangs early never reads the button. M-Bootloader avoids this, because it reads REC before it starts the application. The USB key avoids it too, because the mask ROM hears it before any firmware runs.

### 4.3. M-Flasher

M-Flasher is an unofficial MIT-licensed tool that works in download mode [FLASHER]. These statements come from its source code (High):

| Command | What it writes |
| --- | --- |
| `m-flasher backup` | No flash. It uploads a loader to RAM, runs it, and draws on the unit's screen. The loader binary was not audited. |
| `m-flasher firmware` | The changed sectors from `0x4000` to the end of the package, and the resources that the package declares. It keeps the boot area and everything from `0xFF000` up. |
| `m-flasher restore` | On the same unit, every difference in the whole 1 MiB, which includes the boot area. On another unit, everything except `0xFF000..0x100000`. The option `--keep-bootloader` leaves out only `0x00000..0x04000`. |
| `m-flasher bootloader` | The changed sectors of the boot area. It installs the bundled M-Bootloader and keeps the chip key. With `--stock` and an official package, it puts the stock bootloader back. |
| `m-flasher restart` | No flash. It resets the unit out of download mode. |

On an FM-1, M-Flasher counts only `0xFF000..0x100000` as factory data (`src/boards.rs`). It does not protect the calibration and Bluetooth sectors at `0xE8000..0xEA000`:

- `restore` with a backup of another unit overwrites them with that unit's data.
- `firmware` accepts an image that reaches up to `0xFF000`, and declared resources over `0xE8000`.
- `restore --keep-bootloader` still writes them, and on the same unit also `key_mac`.

M-Flasher writes in ascending order from `0x04000`. If power fails during the write, the stock bootloader may start half an application. When a sector does not read back as written, M-Flasher tells the user not to switch the unit off and to try again (`src/ops.rs`). A wrong chip key is only logged.

`firmware` and `restore` save a backup first. The published Linux builds are for x86-64 and 64-bit ARM. They need glibc 2.35 or newer and the `sg` kernel module. There is no published 32-bit ARM build (Section 4.4).

M-Flasher aborts when its output closes. This project saw that on 2026-12-22 with `--help` and a pipe that ended early. From the code, the same can happen during a write, so a dropped SSH session can stop one (inferred).

Two reports affect backups:

- Two different units reported the same unit identifier to M-Flasher 0.12.1, so its check for the same unit can pass for the wrong one [FLASHER-61]. When both identifiers are known, the comparison alone decides, and a match allows a write of the whole 1 MiB. A wrong backup can then replace the boot area and `key_mac` too (`src/ops.rs`). The wiki advises labelling backups by hand.
- In one user's run with MvaveFM1Unbricker, a download mode session lasted about one tool run, and the unit then started its firmware again [WIKI-REC]. M-Flasher reuses its running loader (`src/jl.rs`), so the report may not apply to it (inferred).

### 4.4. Routes From a 32-Bit Raspberry Pi 2

Of these routes, this project has used only M-Flasher with a unit. What each tool does comes from its source code (High):

| Route | What it does | Limits |
| --- | --- | --- |
| `fm1_install.py` ([BASE] and [BSP], `tools/`) | Python with mido and python-rtmidi, by the path of Section 4.1. No 64-bit code was seen. On Linux it uses the slower classic protocol. | Needs a running application that answers and a package with Felucca's loader. It writes `0xE0000..0xE5000` and makes no backup. fm1-rust can build such packages and answer the protocol. |
| `fm1_rescue.py` ([BSP] `tools/`) | Python with pyusb, in download mode. It backs up first and never writes below `0x04000`. | Installs only stock V15 or V16, and only when the boot area matches one of them. It cannot flash other builds. |
| M-Flasher, patched build [FLASHER-32] | The commands of Section 4.3. It runs on the Raspberry Pi 2. | It has written one test sector, the boot area, and an application of 20 KiB. Sections 4.5, 4.6, and 4.9 hold the results. |

M-Flasher 0.13.0 does not build for 32-bit ARM, because one compile-time check of the size of a MIDI structure fails. Six of its bounds checks can also wrap at 32 bits on a corrupt flash table. The branch of [FLASHER-32] fixes both defects and adds tests for the bounds checks.

This project tested the patched build of commit `428481d3a824b8051b6c93c6698f4c9a990d825b` on 2026-12-22. The binary built from it on the Raspberry Pi 2 has the SHA-256 `6bfc61f69d1dc4d622836dcd17269f372b5e1391af34a94ff04a427989e31c05`. All 130 tests that ran passed on the Raspberry Pi 2 and on x86-64. About 20 of them skip some or all of their checks because they need vendor files, and one test that opens a MIDI port was not run.

This project also checked the Raspberry Pi 2 on 2026-12-22:

- Before the power supply was changed, the kernel log showed four undervoltage events, each lasting 3 to 7 s. One came around power-on. Two began within about 6 s of the unit being detected on USB. The fourth lasted 6 s and came more than 11 hours later, with the unit already connected, while a login session and a package installation started. Connecting the unit is therefore not the only trigger, and the load of the computer itself is a likely one (inferred).
- `vcgencmd get_throttled` printed `0x50000`. Undervoltage and throttling had occurred since power-on and were not present at that time.
- Several other power supplies and cables still gave undervoltage with the unit connected.
- Switching off the 5 V of the USB ports stopped the undervoltage. With the 5 V off and the unit connected, a full load on all four cores for 10 minutes caused no undervoltage event, and all 291 readings were clear. With the 5 V on, 40 s of the same load caused one event.
- With the 5 V on and the unit charging, bits 0 and 2 of the value from `vcgencmd get_throttled` were set in every reading of two short checks, which printed `0x50005`. With the 5 V off, both bits cleared within 15 s.

This command switches the 5 V off:

```sh
uhubctl -l 1-1 -p 2 -a off
```

On this model it switches all four USB ports together. The network port has its own control. A restart of the computer loses the setting.

With the 5 V off, the unit still communicates over USB and works from its battery, also in download mode, during backups, and after a restart. It does not charge. It left USB and came back twice, into download mode and out of it, with no undervoltage event. Plugging in the cable with the 5 V off has not been tested.

`uhubctl` printed `Port 2: 0000 off`. No meter was used, so the conclusion that the 5 V is really off rests on this output and on the behaviour of the unit (inferred).

### 4.5. First Backups of This Unit

This project made these measurements on 2026-12-22, with the owner's approval and presence. The unit ran stock V15, and the tool was the patched build of Section 4.4 on the Raspberry Pi 2. No flash was written.

- The `7D` message, sent by M-Flasher, put the unit into download mode within seconds. `m-flasher restart` started V15 again.
- The udev rule of M-Flasher and the `sg` module of the kernel worked.
- Two backups in one session are identical. Each has 1,048,576 bytes, and each read matched the CRC32 that the chip computed. One read took 2.3 s, which is about 455 KB/s.
- M-Flasher reported the model FM-1, the stock bootloader, an application that is `OK`, the chip key `0x980F`, and the flash `0xB36014`, which it calls the new chip.
- `m-flasher restore --keep-bootloader` with the first backup printed "Nothing to write".

Section 4.2 of `docs/research/hardware.md` describes the content of the flash.

### 4.6. Installing M-Bootloader on This Unit

On 2026-12-22 the owner approved installing M-Bootloader 3.1 in the boot area, in place of the recovery dongle as the way back from a build that fails early. This project made these measurements on that day, with the unit and the tool of Section 4.5 and the 5 V of the USB ports off. No undervoltage occurred. These were its first flash writes to the unit.

1. A third backup was identical to the first two. V15 had started in between, so that start changed no flash.
2. A trial write of the blank sector `0xD0000..0xD1000` passed its CRC check and read back exactly. The sector was then restored to blank, and the whole flash matched the original again.
3. `m-flasher bootloader` wrote the four sectors of `0x00000..0x04000`, and the CRC32 that the chip computed matched. A full backup afterwards differed from the original in those four sectors only.
4. V15 started with M-Bootloader.
5. The owner switched the unit off, and then on with REC held for about 3 s. The screen stayed dark, the unit appeared as `4c4a:8057`, and M-Flasher read the flash. `m-flasher restart` started V15 again.

The installed version is `3.1-f71b87f`. The file is the one that M-Flasher 0.13.0 bundles, and its SHA-256 equals the published one [MBOOT-REL]:

```text
9e6dd8b83c0f258e1533bea9a39bf1226a6ff4315bb4b4c730df89f6e3a33393
```

M-Bootloader reads REC before it looks at the application, and it enters download mode when REC is held for 1 s ([MBOOT], High). It reads REC before it touches the flash. REC at power-on therefore works with an application that is absent or corrupt, or that hangs (inferred). A run of the release binary in the emulator, with a missing and with a corrupt application, agrees with this. On this unit, REC was tried only with working applications, which were V15 and a test build of this project (Section 4.9).

The way back has these limits:

- A damaged boot area takes M-Bootloader with it. Only a USB key helps then. M-Bootloader does not stop an application that erases the boot area (inferred from [MBOOT], High).
- REC does not interrupt an application that hangs. Someone has to switch the unit off and on.
- `m-flasher restore` with a backup from before the installation puts the stock bootloader back, unless `--keep-bootloader` is given (Section 4.3). An official M-VAVE update puts it back too ([MBOOT-README], High).

Two ways lead back to the stock bootloader. Neither has been tried on this unit:

- `m-flasher restore` with a stock backup and without `--keep-bootloader`.
- `m-flasher bootloader --stock FM-1_015.fwsc`, with the file of Section 5.

One user reports crashes on one unit with M-Bootloader when both cores ran at 360 MHz. The same unit worked with both stock bootloaders, and with M-Bootloader at 320 MHz. The cause is unknown, and the report does not name the version of M-Bootloader ([FLASHER-55], Low).

No register dump of the state that version 3.1 hands to the application was found. A dump of version 2.3 on another FM-1 matches the V15 bootloader in the clock and flash registers ([MBOOT-STOCK], that project's measurement, Medium). On this unit, the clock registers match too (inferred, Section 2.3 of `docs/research/hardware.md`).

### 4.7. RAM Reader on This Unit

This project made these measurements on 2026-12-23 on the unit of Section 4.6, with M-Bootloader 3.1 and stock V15. The tool was the M-Flasher build of Section 4.5 on the Raspberry Pi 2, and no flash was written. The RAM reader of `tools/ram-reader/` was 160 bytes long, and its SHA-256 starts with `d49b9852`.

- `m-flasher run-ram` started the RAM reader at `0x01C30000` in download mode, and it answered reads. Two reads in one session returned the same bytes. `m-flasher info` and `m-flasher restart` worked afterwards.
- The 268 bytes from `0x01C7F000` looked like the random contents of RAM after power-on. They were the same after `m-flasher restart`, a run of V15 for a few seconds, the `7D` message, and a second entry into download mode. The RAM therefore kept its contents over these resets, and neither M-Bootloader 3.1 nor V15 wrote there in that time (both inferred from the equal contents).
- `uhubctl`, run through `sudo`, switched the 5 V off, and bits 0 and 2 of the value from `vcgencmd get_throttled` were clear within 15 s.
- `vave-unit records` decoded the dump on the Raspberry Pi 2, and `vave-unit status` exited with 8 under V15.

These measurements do not cover a watchdog reset. Section 4.9 does.

### 4.8. Timing Program on This Unit

This project ran its timing program (`docs/design/ram-timing.md`) on 2026-12-23 on the same unit, with the same M-Flasher and M-Bootloader. The program was built from commit `ab7fa1e`, and each of its two builds ran once. No flash was written.

- The `7D` message took V15 to download mode. `m-flasher run-ram` started the program at `0x01C31000`, and the program answered all 20 commands and the read of its results.
- After each run, `m-flasher restart` started V15, which answered `vave-unit status` with exit code 8.
- The unit neither hung nor reset. The longest command takes at most 5.4 million cycles by the highest estimate, which is 0.11 s at 48 MHz, so nothing is known about a watchdog with a longer period.
- TIMER4 was stopped and bits 0 to 2 of `DBG_CON` were clear when the program started.

The second version ran on the same day, built from commit `a9cd1b7`, once at each level. It wrote no flash either.

- The program answered all 44 commands and the read of its results, at both levels.
- After each run, V15 ran again. The unit neither hung nor reset.
- The longest command took 0.12 s, so nothing is known about a watchdog with a longer period.
- TIMER4 was stopped and bits 0 to 2 of `DBG_CON` were clear when the program started.

Section 2.2 of `docs/research/hardware.md` holds the times.

### 4.9. First Bootstrap Session on This Unit

This project made these measurements on 2026-12-24 between about 21:20 and 22:50 UTC, on the unit of Section 4.6 with M-Bootloader 3.1. The owner was present. The tool was the patched M-Flasher build of Section 4.4 on the Raspberry Pi 2, started by the recipes of `docs/design/flash-gate.md`. The image was `vave-firmware-test`, the silent test build with the feature `recovery-test`, at 320 MHz (Section 2.3 of `docs/research/hardware.md`). It was the first firmware of this project on the unit.

The session took two attempts, each with a `just flash-bootstrap` of its own, because the first one ended with a false failure:

| Attempt | Commit | Written at | Over | End |
| --- | --- | --- | --- | --- |
| First | `76106efb` | 21:42 UTC | Stock V15 | A false failure of `failed-starts` |
| Second | `0bd3c531` | About 22:37 UTC | The build of the first attempt | All five functions proven |

The first write installed the 5 sectors of `0x04000..0x09000`. M-Flasher verified it by CRC32, and the firmware answered after the restart that followed each write. The patched M-Flasher therefore writes an application of 20 KiB correctly. A larger one has not been tried.

#### Recovery Functions

`vave-unit prove` measured these times from the trigger, or from the start of the step for `rec`:

| Function | Second attempt | First attempt |
| --- | --- | --- |
| `watchdog` | Answered again after 10,746 ms | 10,719 ms |
| `failed-starts` | In download mode after 33,886 ms, with reason 2 | 33,785 ms, with reason 2 |
| `usb-recovery` | Left USB after 457 ms, and in download mode after 1,224 ms, with reason 1 | Not run |
| `keep-alive` | Left USB after 300,104 ms, and in download mode after 300,865 ms, with reason 3 | Not run |
| `rec` | Switched off after 8.9 s, and in download mode after 13.5 s, with the records lost | Not run |

- The ROM reached download mode after the recovery core had reset the chip at 320 MHz. The core asks for the core reset first and for `PR_PWR` 100 ms later, and the results do not show which of the two acted.
- After the watchdog resets of `failed-starts`, the core also reached download mode. That step has four watchdog resets, so one takes about 8.5 s with the start that follows it (calculated). This fits the watchdog period of 8 s that other projects give (inferred).
- The unit stayed in download mode for several minutes, several times. This speaks against a watchdog that still runs there (inferred). Nobody read the watchdog register in download mode.
- `rec` tested M-Bootloader with a build of this project installed. M-Bootloader reads REC before it starts the application, so the core's own check of REC was not tested (inferred).

#### Boot Record and Reset Causes

- The boot record survived the watchdog reset. Its count was 0 before and 1 after.
- The records were lost when the unit was switched off for a few seconds in the step `rec`.
- After the watchdog reset, P33 register `0x12` named the watchdog (`0x04`), and the system reset cause read `0x01`, power-on.
- After `m-flasher restart`, the first attempt showed power-on (`0x01`) in P33 and a core reset (`0x20`) as the system reset cause. Later starts from download mode showed the core reset too, but P33 still named the watchdog. The cause in P33 can therefore come from an earlier reset (inferred).

#### False Failure in the First Attempt

The step `failed-starts` ended with `found 0 units in download mode, expected 1`. The unit had done what it must do, and its boot record held reason 2.

`lsusb` shows a unit about 1 s before Linux attaches its `/dev/sg` device. The kernel log has the two events at 21:48:11 and 21:48:12. M-Flasher finds a unit only through that device, so this gap is the most likely cause (inferred). The owner cleared the failure with `just flash-forget-failure`. `scripts/flash-unit` has waited for the device since commit `0bd3c531`, and the second attempt passed.

#### Restart With REC Held

After the proof of `rec`, the script restarted the unit about 4 s after it had been switched on. The owner still held REC, as the owner confirmed, so the unit entered download mode again. `just unit-restart` with REC released started the firmware.

## 5. Recovery

| Situation | Path | Confidence |
| --- | --- | --- |
| The application runs and answers MIDI | Install again, by Section 4.1 or 4.2 | High |
| An update stopped and its loader is still up | Run the same install again | Medium |
| An update stopped and the unit shows nothing on USB | REC at power-on with M-Bootloader, if the update left the boot area alone. Otherwise the USB key at power-on. | Medium |
| The unit shows `4c4a:8057` | `m-flasher firmware`, or `m-flasher restore --keep-bootloader` with this unit's backup. Plain `restore` also writes the boot area and can remove M-Bootloader, so it comes last. MvaveFM1Unbricker is another tool. | High |
| A write in download mode failed or stopped | Leave the unit on, and run the same command again | High |
| The application crashes and has a boot guard | Leave the unit on until the guard enters recovery | Medium |
| No USB at all | REC at power-on with M-Bootloader (Section 4.6). If that fails, or with the stock bootloader, the USB key from a dongle at power-on. The author of M-Unbricker reports a repaired FM-1 that hung at start with no USB [UNBRICKER]. | High |
| The boot area is damaged | USB key, which the wiki says works without the bootloader. No repaired unit was found. | Low |

A dongle sends the word `0x16EF` on D+ and D-. FM-1 Transporter runs on an RP2040 board and needs three wires: D+, D-, and ground. The 5 V line stays unconnected, because the unit runs on its battery [TRANSPORTER] [WIKI-REC]. The working wiring in M-Bootloader's specification also has a pull-up resistor of 2.2 kOhm to 3.3 V on each data line [MBOOT], so the wiring depends on the dongle.

The USB key only opens download mode. M-Unbricker, which sends the key from a second FM-1, goes further: it writes a new bootloader and erases everything else up to `0xFF000` [UNBRICKER]. On an FM-1 that includes the calibration and Bluetooth sectors, so a verified backup must exist first.

The factory image for this unit is V15, because the owner states that it ran version 15 or older before h1. The owner reinstalled V15 on 2026-12-22. The file is `sdk/firmware/FM-1_015.fwsc` in M-VAVE's repository [OPEN]. The wiki gives this SHA-256 for it [WIKI-REC]:

```text
db1642b2b6fa5c2cccb11ffd13878068bb28601678d3644049f99dc40e7edb8a
```

M-VAVE's download address now serves V16. Going from V16 back to V15 leaves garbage presets and wrong pitch [WIKI-REC], so installing V16 is not a recovery step for this unit.

## 6. Reported Failures

| Case | Cause | Outcome on 2026-12-22 |
| --- | --- | --- |
| [Felucca 61](https://github.com/hugelton/Felucca/issues/61), 2026-10-05 | Division by zero on old preset data | Recovered in download mode |
| [Transporter 15](https://github.com/kurogedelic/FM-1-transporter/issues/15), 2026-12-14 | Third-party install on the newer flash chip, no USB | Recovered to V15 with an ESP32-S3 |
| [Transporter 6](https://github.com/kurogedelic/FM-1-transporter/issues/6), 2026-11-12 | Failed again after a later update | Unresolved |
| [Felucca 343](https://github.com/hugelton/Felucca/issues/343), 2026-12-01 | USB lost during an install, newer flash chip | Unresolved |
| [Felucca 353](https://github.com/hugelton/Felucca/issues/353), 2026-12-19 | Switched off during an install, newer flash chip | Unresolved |
| [SLOOP 185](https://github.com/isod89/sloop-fm1/issues/185), 2026-10-20 | Black screen on a new unit | Unknown |
| [SLOOP 314](https://github.com/isod89/sloop-fm1/issues/314), 2026-12-20 | Black screen, installer finds no unit | Unresolved |

## 7. Hazards

The severities are a judgement made from these sources. Flash wear, pin settings, and battery heat are general engineering caution, and no report of such damage was found.

| Hazard | Severity | Reversible | Mitigation |
| --- | --- | --- | --- |
| The boot area is erased or half written | Critical | Not demonstrated | Write from `0x4000` up only |
| `key_mac` is lost | Critical, where the sector holds data. It is blank on this unit. | Only from this unit's backup | Two matching backups, no full-chip erase |
| The calibration and Bluetooth sectors are lost | High. The known loss is the stock Bluetooth. | Only from this unit's backup | The same, and a check of every write against `0xE8000..0xEA000` |
| The running firmware erases the wrong sector | Critical in the boot area, which also holds M-Bootloader | As for that region | A fixed allow-list in the lowest-level flash routine, and a check for flash code in each build |
| The chip key or one-time memory is written | Critical | Unknown on this chip | Never send a key-write command to a loader |
| Sudden full-scale audio | High, to hearing and to the speaker | Hearing damage is not | Nothing in the jack, muted start, limiter. An empty jack does not silence the built-in speaker, MASTER works only if the firmware applies it, and a hang repeats the last block (Section 5 of `docs/research/hardware.md`). One project reports a very loud noise bug [GM]. |
| The application hangs before USB starts | High | Yes, with REC at power-on and M-Bootloader, or with a USB key | M-Bootloader installed and REC tested before the first own build (Section 4.6) |
| Power or cable lost during a write | High | Often, with a USB key at worst | Full charge, direct cable, no restart before the write is verified |
| Firmware does not know the newer flash chip | High | Yes, in download mode | Read the identifier first, support both chips |
| Core voltage or clock raised | Medium to high | Instability yes, damage unknown | Set 320 MHz at start-up, given the reports in Section 9 of `docs/research/hardware.md`. The V15 bootloader hands over 360 MHz, and M-Bootloader 3.1 does too (inferred, Section 2.3 of the same document). Also, no code that sets the clock was found in fm1-rust. |
| Wrong pin direction or voltage | Medium to high | Unknown | Use known board settings, probe no unknown registers |
| Flash wear from repeated writes | Medium | No | Write only changed sectors, spread project saves |
| Battery charging and heat | Unknown | Unknown | Leave the charger registers alone |

## 8. Testing Without a Person Nearby

- Cutting USB power does not reset the unit, because it runs on its battery [LUNAR].
- M-Bootloader catches an application with a bad CRC or one that returns. It does not catch one that starts and then hangs [MBOOT]. A person then has to switch the unit off and on with REC held (Section 4.6).
- fm1-rust has a watchdog driver and a function that enters download mode ([RUST-BSP], code, High). A code search on 2026-12-22 found no failed-boot counter and no handler for the `7D` message in it (Medium).
- The watchdog of fm1-rust can be started only after its board set-up has run, because the function belongs to the finished board ([RUST-BSP] `fm1/src/power.rs`, `fm1/src/lib.rs`, code, High). The bootloader leaves the watchdog off ([MBOOT], High).
- fm1-rust's function for download mode does not stop the watchdog. Whether a running watchdog survives that reset is unknown ([RUST-BSP] `fm1/src/lib.rs`, code, High). felucca-bsp resets through `PR_PWR` instead ([BSP] `chip/fm1_sys.h`, code, High).
- In fm1-base the USB interrupt only notes the `7D` message, and the main loop acts on it. A stopped main loop therefore blocks the command ([BASE] `device/main_fm1.c`, [BSP] `chip/usb.c`, code, High).
- fm1-base counts a start as failed until the firmware has run for 30 s ([BASE] `device/main_fm1.c`, code, High). Records left in RAM by another build have sent units to download mode by mistake ([BASE] `device/bootguard.h`, [WIKI-BOOT], High).
- RAM at `0x01C7F000..0x01C7F800` kept every sampled word over a core reset into download mode, on one FM-1 with M-Bootloader 1.2 ([ISA-APP], that project's measurement, Medium). The same project's test application kept its journal, elsewhere in RAM, over a watchdog reset ([ISA-APP2], that project's measurement, Medium). On the unit of this project, with M-Bootloader 3.1, 268 bytes from `0x01C7F000` kept their contents over a restart into V15 and the way back to download mode (Section 4.7). The boot record there also survived a watchdog reset (Section 4.9). No measurement was found for a unit with the V15 bootloader, or for a reset through `PR_PWR` by itself.
- No tested recovery of a hung unit without a person was found. Someone must be able to reach the power switch.

## 9. Conflicts Between Sources

| Topic | Conflict | Handling |
| --- | --- | --- |
| When the USB key is heard | At power-on [WIKI-REC], or also after a watchdog reset [TRANSPORTER-CV] | Power-on is assumed. The repository check found no support for the watchdog claim. |
| Whether only a USB key helps a hung unit | One wiki page says so. Another lists the buttons of M-Bootloader, and firmware with a boot guard. | Both hold, for different units. A unit with the stock bootloader and no boot guard needs the USB key. This unit has M-Bootloader. |
| Recovery button of h1 | REC in its README, OCT- in its research notes | REC, which the code of fm1-base confirms |
| Damage to the boot area | One site says that nothing can erase the ROM bootloader [HUB]. One project warns that USB rescue "may stop working" if power fails during a boot area write [MAC]. | The mask ROM is separate from the boot area. Recovery from a damaged boot area counts as unproven. |
| Protection in felucca-bsp | The web research said that the bootloader and calibration are refused. The code excludes them only by default. | This project needs its own check |
| M-Flasher `backup` | Described as read-only. It writes RAM and draws on the screen. | Stated in Section 4.3 |
| FM-1 Transporter and the newer flash chip | Listed as supported [HUB]. Its host tool accepts only `0x856014`. | The code wins. MvaveFM1Unbricker accepts both. |

## 10. Open Questions

1. Is the 5 V of the USB ports really off after the `uhubctl` command of Section 4.4? A meter at a port would show it.
2. Do the two ways back to the stock bootloader work on this unit (Section 4.6)?
3. Is the data at `0xE8000..0xEA000` the original data of this unit?
4. Does a USB key reach download mode on this unit? It is the only known way back from a damaged boot area.
5. Does a USB key work after a watchdog reset? The answer decides whether recovery without a person is possible.
6. Why did one unit crash with both cores at 360 MHz under M-Bootloader, and does version 3.1 hand over the same state as the V15 bootloader (Section 4.6)? The clock registers match on this unit (inferred). The flash registers have not been compared.
7. Does a running watchdog survive the reset into download mode? If it does, it could restart the unit during a flash. The recovery core of this project stops the watchdog first, and the unit then stayed in download mode for minutes (Section 4.9).
8. How do the chip's one-time memory and secure boot behave? No source describes them.

## 11. References

All pages were read on 2026-12-22. A date in an entry is the date of the source, and "undated" means that it shows none.

- [BASE] fm1-base, main, <https://github.com/charlesvestal/fm1-base>.
- [BSP] felucca-bsp, main at c72d40e, <https://github.com/hugelton/felucca-bsp>.
- [FLASHER] M-Flasher 0.13.0, 2026-12-20, <https://github.com/jvitkauskas/m-flasher>.
- [FLASHER-32] Fork of M-Flasher 0.13.0, branch `fix/32-bit-arm`, 2026-12-22, <https://github.com/g-whiz/m-flasher>.
- [FLASHER-55] M-Flasher issue 55, comments of 2026-11-14 and 2026-11-15, <https://github.com/jvitkauskas/m-flasher/issues/55>.
- [FLASHER-61] M-Flasher issue 61, 2026-11-16, <https://github.com/jvitkauskas/m-flasher/issues/61>.
- [GM] fm1-gm, undated, <https://raw.githubusercontent.com/jartificer/fm1-gm/main/README.md>.
- [H1] h1, main, <https://github.com/jakehandy/h1>.
- [HUB] The Firmware Hub, a third-party site, undated, <https://thefirmwarehub.com/tools/rescue/>.
- [ISA-APP] pi32v2-isa, `hw/fm1-2026-10-24-app/README.md`, 2026-10-24, <https://github.com/jvitkauskas/pi32v2-isa>.
- [ISA-APP2] pi32v2-isa, `hw/fm1-2026-10-24-app2/README.md`, 2026-10-24, <https://github.com/jvitkauskas/pi32v2-isa>.
- [LINUX-UPDATE] fm1-linux-update, undated, <https://raw.githubusercontent.com/fuleo/fm1-linux-update/main/README.md>.
- [LUNAR] Lunar Modulator, handoff notes, undated, <https://raw.githubusercontent.com/ip2k/lunar-modulator/main/HANDOFF.md>.
- [MAC] fm1-mac-recovery, undated, <https://github.com/HuskiePJN/fm1-mac-recovery>.
- [MBOOT] M-Bootloader specification, 2026-12-21, <https://raw.githubusercontent.com/jvitkauskas/m-bootloader/main/docs/SPEC.md>.
- [MBOOT-README] M-Bootloader, `README.md`, main, <https://github.com/jvitkauskas/m-bootloader>.
- [MBOOT-REL] M-Bootloader release 3.1, <https://github.com/jvitkauskas/m-bootloader/releases/tag/v3.1>.
- [MBOOT-STOCK] M-Bootloader, `docs/STOCK-V15-V16.md`, probes of 2026-11-14 and 2026-11-21, <https://github.com/jvitkauskas/m-bootloader/blob/main/docs/STOCK-V15-V16.md>.
- [OPEN] M-VAVE, FM1 Open SDK, main, <https://github.com/m-vave/fm1_open>.
- [OPEN-20] FM1 Open issue 20, 2026-11-05, <https://github.com/m-vave/fm1_open/issues/20>.
- [RUST-BSP] fm1-rust, `fm1/README.md`, main at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [TRANSPORTER] FM-1 Transporter, undated, <https://github.com/kurogedelic/FM-1-transporter>.
- [TRANSPORTER-CV] Fork of FM-1 Transporter, undated, <https://raw.githubusercontent.com/charlesvestal/FM-1-transporter/main/README.md>.
- [UNBRICKER] M-Unbricker, main, <https://github.com/jvitkauskas/m-unbricker>.
- [WIKI-BOOT] FM-1 wiki, Boot Chain and Bootloaders, 2026, <https://raw.githubusercontent.com/fm1-dev/wiki/master/docs/Boot-Chain-and-Bootloaders.md>.
- [WIKI-FLASH] FM-1 wiki, Flash Storage, 2026, <https://fm1-dev.github.io/wiki/Flash-Storage.html>.
- [WIKI-REC] FM-1 wiki, Recovery, 2026, <https://raw.githubusercontent.com/fm1-dev/wiki/master/docs/Recovery.md>.
- [WIKI-UPDATE] FM-1 wiki, Update Protocol and Installers, 2026, <https://raw.githubusercontent.com/fm1-dev/wiki/master/docs/Update-Protocol-and-Installers.md>.
