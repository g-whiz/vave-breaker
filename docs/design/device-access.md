# Device Access

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-24 |
| Applies to | Every agent and person that connects to, reads, or flashes the unit |

## Abstract

Agents may flash the application area of the unit without asking, but only after several conditions are met. The owner requires backups, M-Bootloader with a tested REC button, emulator tests, and recovery functions in every build. This document proposes further conditions, above all that the recovery functions have first been proven on the unit with the owner present. Writes to the boot area or to the unit's own data always need the owner's approval, and a full-chip erase never happens. The document states the rules, the first session, the checks on each build, and the ways an agent gets feedback.

## 1. Introduction

There is one unit and no spare. Agents need to test on it without waiting for a person, and a mistake in the wrong flash range can damage it for good. The rules allow what is recoverable and stop at what is not.

An agent can follow this document without reading the research. `docs/research/device-safety.md` holds the facts and sources behind it.

No agent may flash the unit unattended until the owner's attestation is complete (Section 8.2). A line in `AGENTS.md` or in this document does not replace it, because agents edit both files.

## 2. Requirements Language

Best Current Practice (BCP) 14 defines the key words in this section.

The key words "MUST", "MUST NOT", "REQUIRED", "SHALL", "SHALL NOT", "SHOULD", "SHOULD NOT", "RECOMMENDED", "NOT RECOMMENDED", "MAY", and "OPTIONAL" in this document are to be interpreted as described in BCP 14 [RFC2119] [RFC8174] when, and only when, they appear in all capitals, as shown here.

## 3. Terminology

- unit: The owner's FM-1.
- boot area: Flash `0x00000..0x04000`.
- application area: Flash `0x04000..0xDC000`, which holds the application, its samples, and its projects.
- unit data: Flash `0xE8000..0xEA000` and `0xFF000..0x100000`, with radio calibration, the Bluetooth address, and `key_mac`.
- store: The part of the application area that the running firmware may erase and program (Section 9.2).
- download mode: The state in which the mask ROM of the chip accepts commands over USB. The unit then shows the USB identifier `4c4a:8057`.
- M-Bootloader: The open-source bootloader that replaces the stock one in the boot area. It enters download mode when REC is held at power-on, before it starts the application.
- recovery dongle: An RP2040 board that sends the USB key signal, which puts the chip into download mode at power-on. It is needed only when the boot area is damaged.
- recovery computer: The computer that makes backups, restores them, and flashes builds. It is the Raspberry Pi 2. An x86-64 Linux computer is the fallback, and it is the recovery computer while the unit is connected to it.
- `7D` message: The SysEx message `F0 22 24 35 7D F7`, which asks the running firmware to enter download mode.
- `7F` message: The SysEx message `F0 22 24 35 7F F7`, which starts an update through the running firmware and erases flash.
- recovery core: The small part of the firmware that brings the unit back to download mode (Section 9.1).
- bootstrap session: A session with the owner present that proves a version of the recovery core on the unit (Section 5.2).
- test build: A build for development, with the keep-alive timer on and a silent analogue output (Section 9).
- audible build: Any build whose analogue output is not silenced. It is never a test build. A release build is an audible build.
- release build: A build for normal use, which runs with no host, so its keep-alive timer is off.
- attestation: The owner's record, kept outside the repository, of what has been proven on the unit (Section 8.2). It is not an approval.

## 4. Safety Rules

SAFE-1 to SAFE-7 are owner decisions of 2026-12-22, except for the additions that SAFE-5 and SAFE-6 mark. Those additions and SAFE-8 to SAFE-21 are proposals. The addition to SAFE-6 and SAFE-8 to SAFE-21 bind agents until the owner decides on them, and they narrow what SAFE-2 allows.

| Rule | Requirement | Reason |
| --- | --- | --- |
| SAFE-1 | An agent MUST NOT flash the unit before every condition of Section 5.1 is met. | Without a backup and a way back into download mode, a failed flash can be final. |
| SAFE-2 | An agent MAY flash the application area without asking once those conditions are met. | The application area is expected to be recoverable with M-Bootloader and a person who holds REC at power-on. REC was tried on the unit only with applications that work (Sections 4.6 and 4.9 of `docs/research/device-safety.md`). |
| SAFE-3 | An agent MUST get the owner's approval before each write to the boot area or to unit data. | Loss of either can be permanent. The boot area holds M-Bootloader, so damage there also removes REC at power-on. |
| SAFE-4 | Nobody runs a full-chip erase. | It destroys the boot area and the unit data together. |
| SAFE-5 | Nothing except the USB host is connected to the unit. No headphones or speakers are connected while test firmware runs. Addition to the owner's decision (proposal): the recovery dongle is the one exception, while the owner tests or uses it. | A bug can produce full-scale noise. The unit has a built-in speaker, so an empty headphone jack does not make it silent (Section 9.4). |
| SAFE-6 | Backup, recovery, and flashing run from the recovery computer. Addition to the owner's decision (proposal): an agent MUST NOT write flash from the Raspberry Pi 2 unless every condition of Section 5.4 is met. | Undervoltage or a dropped SSH session can interrupt a write. |
| SAFE-7 | V15 is the factory image for this unit. An agent MUST NOT install V16. | The unit ran V15 before the firmware of this project, and going back from V16 corrupts presets and pitch. |
| SAFE-8 | An agent MUST get approval before it writes flash outside the application area, which includes `0xDC000..0xE8000` and `0xEA000..0xFF000`. | Stock V15 stages updates in the first range and keeps patches and resources in the second. A blank sector there is not free, because V15 may still use it. |
| SAFE-9 | An agent MUST NOT write the chip key, one-time memory, charger registers, or registers that no source describes. | The effect is unknown and may be permanent. |
| SAFE-10 | An agent MUST stop and tell the owner when the unit does not return after a flash, as Section 5.3 defines it. | A second attempt can remove evidence or make the state worse. |
| SAFE-11 | One agent uses the unit at a time. | Two sessions can interrupt a write. |
| SAFE-12 | A command that reads or writes flash MUST stop unless exactly one unit is in download mode. | Every FM-1 shows the same USB identifier in download mode, so the identifier does not say which unit it is. |
| SAFE-13 | Firmware of this project MUST set the CPU clock to 320 MHz at start-up. A higher clock, or core voltages above those that fm1-rust sets at start-up, need approval. | The V15 bootloader hands over 360 MHz. M-Bootloader 3.1 does too (inferred, Section 2.3 of `docs/research/hardware.md`). A build that leaves the clock alone would then exceed the limit. If the state ever differs, the guard and the speed check of `docs/design/clock-and-status.md` cover it. Units have crashed at higher clocks. |
| SAFE-14 | An agent MUST NOT send the SysEx message `F0 22 24 35 7F F7` or run an installer that sends it. Only the owner can lift this rule, by approving writes to `0xE0000..0xE5000`. | The message alone erases that range, even when no host answers afterwards. |
| SAFE-15 | While the unit is in download mode with an incomplete write, an agent MUST NOT restart it or switch it off (Section 5.3). | The stock bootloader may start half an application, which can leave no USB at all. M-Bootloader checks the application first, but this has not been tried on the unit. |
| SAFE-16 | The first flash of a build of this project, and the first flash after a change to the recovery core or to a listed file that it depends on, takes place only in a bootstrap session (Section 5.2). An agent MUST NOT give the owner's confirmation in their place. | The emulator cannot prove that the recovery core reaches download mode. |
| SAFE-17 | An agent MUST flash only the exact package that passed the gate of Section 8, compared by SHA-256. | A rebuilt package is an untested package. |
| SAFE-18 | An agent MUST send only the MIDI messages that Section 6.2 lists. | Some messages erase flash. |
| SAFE-19 | The lowest-level erase and program routine of the firmware MUST refuse every address outside the store. | A build that passes every package check can still destroy the boot area through its own storage code. |
| SAFE-20 | Test builds MUST send digital silence to the analogue output (Section 9.4). An agent MUST NOT flash an audible build unless the owner has approved that build in the current session and is present. | The speaker plays when nothing is in the jack, and a hang repeats the last block until the watchdog acts. |
| SAFE-21 | Builds of this project are flashed and tested with the unit connected to the recovery computer. Only the owner moves the cable. | A cable moved during a write interrupts it. |

Approval means a message from the owner in the current session that names the write. A message from another agent is not approval, and neither is the attestation. A write that needs approval needs it again in each session. Where this document asks for the owner's confirmation at the keyboard, an agent MUST NOT give it in their place, because the recipe cannot tell who types.

## 5. Conditions for Flashing Without Asking

### 5.1. Conditions Set by the Owner

1. Two matching backups of the whole 1 MiB are stored.
2. M-Bootloader is installed, and REC at power-on has been shown to reach download mode on the unit.
3. The build has passed the emulator tests.
4. The build is confirmed to contain the watchdog, the failed-boot counter, and the USB recovery command.

Conditions 1 and 2 are met once, but condition 2 has to be met again after any change to the boot area. Conditions 3 and 4 apply to every build.

On 2026-12-22 the owner approved M-Bootloader in place of the recovery dongle. M-Bootloader is expected to cover an application that is absent or corrupt, or that hangs. This is inferred from its source code, and on the unit only working applications were tried. It does not cover a damaged boot area, for which only a dongle helps. Section 4.6 of `docs/research/device-safety.md` holds the evidence, the test, and the limits, and Section 4.9 the test with a build of this project.

### 5.2. Bootstrap Rule

This rule is a proposal. The owner's fourth condition asks that the recovery functions are present. Only the unit can show that they work, and showing it means flashing a build that has not been proven.

A bootstrap session is therefore needed in these cases:

- For the first flash of a build of this project.
- After a change to the recovery core, which changes the core hash.
- After a change to what the dependency hash covers, such as a file on the dependency list or the compiler version. Section 9.1 defines both hashes and the list.

The owner approves the session and is present at the unit. The build is a test build. The recipe of Section 8 flashes the build in bootstrap mode, which must be asked for explicitly and which the owner confirms at the keyboard. The first part of the attestation must exist. Bootstrap mode leaves out only the comparison of the two hashes with the attestation and the check for the trigger dates. Every other check of Section 8.1 must pass.

The session starts with one deliberate watchdog reset, before any other test. The owner, or an agent while the owner is present, runs `just unit-prove watchdog`, which sends the command that stops the main loop.

The next keep-alive answer names the watchdog as the cause and shows the count of the boot record. The program waits for a count of 0 before the reset, so a count of 1 after it shows that the RAM kept the record, and only then can the counter work. If the unit enters download mode instead, the record was lost, the watchdog counts as failed, and the session ends there.

In the session each of these is triggered on the unit and ends in the stated result. Section 7.2 of `docs/design/flash-gate.md` lists the steps of the session and describes the program that triggers each function and checks its result:

| Function | Trigger | Result |
| --- | --- | --- |
| Watchdog | A test command that stops the main loop | The unit restarts, and the next start reports the watchdog as the cause |
| Failed-boot counter | A test command that makes the next three starts fail | The unit enters download mode by itself |
| USB recovery command | The `7D` message, sent while a test command holds the main loop for less than the watchdog period | The unit enters download mode |
| Keep-alive timer | No keep-alive message for `keep_alive_s` (Section 9.1) | The unit enters download mode by itself, within the tolerance of Section 7.2 of `docs/design/flash-gate.md` |
| REC button | REC held while the unit is switched on | The unit enters download mode |

M-Bootloader reads REC before the recovery core does. The last trigger therefore proves that REC still reaches download mode with a build of this project installed, and it does not test the core's own check (open question 9 in Section 11).

Unattended flashing starts only after all five have succeeded and the owner has recorded both hashes and the dates in the attestation.

If a function fails, the session ends. The failure is stored for the two hashes of that build, the attestation does not get them, and the corrected build needs a new bootstrap session. An unclear result counts as a failure.

If a check could not be made because nothing had triggered the function yet, nothing is stored, and the step can be repeated. The exception is a count of starts that does not return to 0 before the trigger. That is a fault of the recovery core, so the function counts as failed. The step can also be repeated, at most twice in a session, if the unit starts normally because REC was not held. Section 7.2 of `docs/design/flash-gate.md` lists these cases.

If the unit is unreachable, the owner leaves everything connected, switches the unit off, holds REC, and switches it on, once. If it still does not appear on USB, the owner stops and tries nothing else.

### 5.3. Failed or Interrupted Write

After a write, the unit has returned when it answers over USB MIDI as the new build, or when it shows `4c4a:8057` because a recovery function acted. The second case is a failed build and not a lost unit. The agent records which function acted before it flashes anything else.

If `m-flasher firmware` reports an error, or the cable, the host, or the tool fails during a write:

1. Leave the unit switched on and connected. Do not run `m-flasher restart`.
2. Repeat the same command with the same package. On the Raspberry Pi 2, first check condition 2 of Section 5.4. M-Flasher skips sectors that are already right. Do not use the backup that it saves in this run to restore the unit, because that backup holds a mix of old and new data.
3. Stop if the command fails again, or if the unit no longer shows `4c4a:8057`. Leave the unit on. Tell the owner.
4. Restart the unit only after M-Flasher has verified the whole write.

If the unit has not returned 60 s after a restart that followed a verified write, the agent stops and tells the owner (SAFE-10). The owner can then switch the unit off and on with REC held. REC does not interrupt a hang while the unit stays on.

### 5.4. Writes From the Raspberry Pi 2

On 2026-12-22 the owner allowed backup, recovery, and flashing from the Raspberry Pi 2, and the installation of `tmux` and other software on it. The conditions below are proposals of this project that bind agents until the owner decides on them. Every flash write from the Raspberry Pi 2 needs all three, in addition to every other rule of this document:

1. Two matching backups of this unit were made on the Raspberry Pi 2 with the patched M-Flasher build (Section 7.1).
2. The power supply is fixed. It counts as fixed only if, after the change and with the 5 V of the USB ports off, neither connecting the unit nor a full load on all four processor cores for 10 minutes with the unit connected causes an undervoltage event in the kernel log. Before each write, the 5 V is switched off, and after a wait of 15 s the kernel log must show no further undervoltage event. Bits 0 to 3 of the value from `vcgencmd get_throttled` must be clear.
3. Every M-Flasher command that writes flash runs inside `tmux` on the Raspberry Pi 2, and its output is not piped or redirected.

Events before the end of the wait do not count, because the unit charges between sessions with the 5 V on, and that always logs undervoltage on this Raspberry Pi 2 (measured by this project on 2026-12-22). Bits 0 to 3 show the current state. The higher bits record past events, so they do not block a write. Condition 3 exists because M-Flasher aborts when its output closes. Section 4.4 of `docs/research/device-safety.md` holds the undervoltage measurements.

A backup needs none of these conditions, but the agent repeats it after an undervoltage event (Section 7.2).

One more proposal applies to every session with M-Flasher on the Raspberry Pi 2, backups included. Before the session, the agent switches the 5 V of the USB ports off, because several supplies and cables gave undervoltage with the 5 V on. The second command prints the state of the port, and the agent goes on only if it prints `Port 2: 0000 off`:

```sh
uhubctl -l 1-1 -p 2 -a off
uhubctl -l 1-1 -p 2
```

The unit then runs on its battery and does not charge, so the battery must last for the whole session. A restart of the computer loses the setting, so the agent repeats both commands after each one. The recipe of Section 8 switches the 5 V off itself and leaves it off after a write (Section 8 of `docs/design/flash-gate.md`). After the session, if the owner agrees, the agent switches the 5 V on again to charge the unit. This recipe refuses while a write is incomplete:

```sh
just unit-power on
```

Repeating a failed or interrupted write (Section 5.3) is also a write. After an undervoltage event during a write, or if condition 2 is not met for another reason, the agent does not repeat the write. It leaves the unit switched on and connected, and tells the owner.

## 6. Operations

### 6.1. Permissions

| Operation | Permission |
| --- | --- |
| List USB devices, read MIDI, record USB audio, read the log | Allowed |
| Send a message that Section 6.2 lists | Allowed |
| Flash a test build that passes the gate of Section 8 to the application area | Allowed once the attestation is complete |
| Flash an audible build | Approval, and the owner at the unit |
| Restart the unit through its own firmware, or with `m-flasher restart` when no write is incomplete | Allowed |
| Enter download mode and read the flash | Allowed after the first session |
| Run the RAM reader of Section 10 of `docs/design/flash-gate.md` in download mode | Allowed (proposal), because it only reads and is gone after a restart |
| Run the timing program of `docs/design/ram-timing.md` in download mode with `just unit-timing` | Allowed by the owner on 2026-12-23, as described below |
| First flash of a build of this project, or a build whose core hash or dependency hash is not attested | Only in a bootstrap session (Section 5.2) |
| `m-flasher restore --keep-bootloader` | Approval, because it can write unit data |
| `m-flasher restore` without that option | Approval that names the boot area. A backup from before the installation of M-Bootloader removes it, so every other restore uses the option. |
| Install a factory or third-party package | Approval |
| Install or update M-Bootloader, or put the stock bootloader back | Approval each time, because it writes the boot area |
| Update through the running firmware | Forbidden to agents (SAFE-14). If the owner lifts that rule, each update still needs approval, because it writes outside the application area. |
| M-Unbricker | Approval, and only with a verified backup, because it erases `0xE8000..0xEA000` |
| Full-chip erase, or a key write | Never |

On 2026-12-23 the owner told the coordinating agent to go ahead with the timing program when it is ready. The agent had described two stages before: basic operations and single kernels, then the full load and the busy load. The permission covers this program with these two stages, from RAM in download mode. It covers no other program and no flash write.

Agents follow these conditions for each run. They are proposals, because the owner did not state them:

- The program has passed its checks and an independent review. `just unit-timing` runs the checks on the exact file, which it builds from a clean commit, and compares its SHA-256 again on the Raspberry Pi 2.
- Any changed program passes the checks again and gets a new independent review before it runs, not only one that uses another register. The reviewer also reads the instructions that no emulator run executed (Section 7 of `docs/design/ram-timing.md`).
- `just unit-timing` refuses while the unit holds the build of a bootstrap session, and while a failure of a recovery function is stored.

Agents flash from the recovery computer in download mode. It is the only route that is known to stay inside the application area. The unit stays connected to that computer while builds of this project are flashed and tested.

Writes from the Raspberry Pi 2 also need the conditions of Section 5.4. An agent that needs the fallback computer asks the owner to move the cable. If the unit runs a test build, the host that it is connected to must send the keep-alive messages, or the unit enters download mode.

### 6.2. MIDI Messages

An agent sends only these messages:

| Message | Allowed for |
| --- | --- |
| `F0 22 24 35 7D F7`, the `7D` message | Any firmware, under the permission for download mode in Section 6.1 |
| `F0 00 32 45 00 00 00 40 7F F7`, the identity request | Any firmware |
| Note, controller, and clock messages | Builds of this project |
| `F0 7D 56 42 01 F7`, the keep-alive message (proposal, Section 7.2 of `docs/design/recovery-core.md`) | Builds of this project |
| `F0 7D 56 42 03 F7`, the status request (proposal, Section 4 of `docs/design/clock-and-status.md`) | Builds of this project |
| `F0 7D 56 42 10 F7` to `F0 7D 56 42 16 F7`, the test commands (proposal, Section 10 of `docs/design/recovery-core.md`) | Test builds of this project |

Every other message that starts with `F0 00 32` is forbidden. On some stock versions one of those commands erases a flash sector with no check, and it differs from a read command by one bit. The tool that sends messages holds this list and refuses everything else. An agent does not build these messages from data.

### 6.3. What M-Flasher Does Not Protect

M-Flasher treats only `0xFF000..0x100000` as protected data on an FM-1. It does not protect the calibration and Bluetooth sectors at `0xE8000..0xEA000`.

- `firmware` accepts a package whose image reaches up to `0xFF000`, and declared resources that lie over `0xE8000`.
- `restore` with a backup of another unit overwrites `0xE8000..0xEA000` with that unit's data.
- `restore` writes the whole 1 MiB when M-Flasher decides that the backup came from this unit. Two units have reported the same identifier, so a wrong backup can also replace the boot area and `key_mac`.
- `--keep-bootloader` leaves out only `0x00000..0x04000`. Unit data is still written.

The gate of Section 8 is therefore the only protection for the calibration and Bluetooth sectors.

## 7. First Session

This procedure backs up the unit, checks that a backup can be read for a restore, installs M-Bootloader, and tests REC. It is a proposal and starts from stock V15 with the stock bootloader. Sections 4.5 and 4.6 of `docs/research/device-safety.md` hold the results, and Project Status of `AGENTS.md` says which parts are still open.

Only step 11 writes flash. V15 may write to flash when it starts, in the ranges that it uses for its own data (Section 4.2 of `docs/research/hardware.md`).

M-Bootloader may be installed in a later session than the first two backups. That session takes step 1 and then steps 10 to 12, and `FIRST` names a directory with a stored copy of the first backup.

If a stop condition applies, the agent changes nothing further, leaves the unit as it is unless the step says otherwise, keeps every backup made so far, and tells the owner. The session then ends without a complete attestation, so no agent flashes the unit.

### 7.1. Prerequisites

- The owner is present for the whole session and approves it.
- The unit is fully charged, and nothing is in the jacks.
- On the Raspberry Pi 2, `uhubctl` is installed and the 5 V of the USB ports is off (Section 5.4).
- M-Flasher is installed on the recovery computer, with its udev rule:
  - The Raspberry Pi 2 uses the patched build from the branch `fix/32-bit-arm` of <https://github.com/g-whiz/m-flasher>, because the published releases have no 32-bit ARM build. The commit and the SHA-256 of the file are recorded. Section 4.4 of `docs/research/device-safety.md` gives both for the tested build.
  - The fallback computer uses a published release. Its checksum matches the published one. If the release publishes none, the SHA-256 of the file is recorded instead.
- The kernel module `sg` is loaded with `sudo modprobe sg`.
- The commands `lsusb` and `xxd` are installed.
- A USB data cable runs to a port of the computer itself, with no hub. The one exception is a hub with its own power supply, if the owner uses it to fix the undervoltage. It helps only if the test in condition 2 of Section 5.4 passes with it.
- For step 11, the owner has approved the write to the boot area in the current session. On the Raspberry Pi 2, the conditions of Section 5.4 are met.
- Two separate storage devices are ready for the backups.

### 7.2. Procedure

The owner moves the cable and works the switches and buttons. All commands run in one shell, because they share the variables `FIRST`, `SECOND`, `THIRD`, and `FOURTH`. `mktemp -d` makes a new, empty directory for each backup, so each directory holds exactly one image. A repeated attempt runs `mktemp -d` again and never reuses a directory.

On the Raspberry Pi 2, the agent checks the kernel log after each backup, and makes the backup again if the log shows an undervoltage event during it.

1. Switch the unit on. Connect it to the recovery computer. Record the firmware version that the screen shows. Look for units:

   ```sh
   m-flasher find
   ```

   The expected result is one line that starts with `midi` followed by a name with "FM-1". Lines that start with `midi?` are other MIDI ports. Stop if no unit is listed, or more than one.

2. Enter download mode with the `7D` message. No source describes REC at power-on for V15 with the stock bootloader.

   ```sh
   m-flasher download-mode
   ```

   Then run the download mode check:

   ```sh
   lsusb -d 4c4a:8057
   m-flasher find
   ```

   The check passes when `lsusb` prints exactly one line and `m-flasher find` prints exactly one line that starts with `/dev/sg`. If `lsusb` prints a line and `m-flasher find` reports that the `sg` driver is missing, load the module as in Section 7.1 and repeat the check. If `lsusb` prints a line and `m-flasher find` lists no unit, repeat the check after a few seconds, because M-Flasher finds a unit about 1 s later than `lsusb` (Section 4.9 of `docs/research/device-safety.md`).

   Stop if the check still fails. Do not try other MIDI ports by guessing.

3. Make the first backup. The command also prints what the unit is:

   ```sh
   FIRST="$(mktemp -d /tmp/fm1-backup-XXXXXX)"
   m-flasher backup "$FIRST"
   ```

   Stop if the command fails or does not print "Backup saved". Stop unless the model is FM-1, the chip key is `0x980F`, the flash is `0x856014` or `0xB36014`, and the app is `OK`. If the model is printed as `FM-1 (probably)`, ask the owner before going on. Stop if the bootloader is `damaged or missing` or `unreadable`. M-Flasher only logs a wrong chip key and goes on.

4. Make the second backup in the same download mode session:

   ```sh
   SECOND="$(mktemp -d /tmp/fm1-backup-XXXXXX)"
   m-flasher backup "$SECOND"
   ```

   If the unit has left download mode and started V15, return to step 2 and make both backups again. Stop if the command fails for any other reason, or if this happens twice.

5. Compare the two images:

   ```sh
   sha256sum "$FIRST"/*.bin "$SECOND"/*.bin
   ```

   Stop if they differ. No firmware ran between the two reads, so a difference is a read error.

6. Check the size of each image. Look at the start of each part of the unit data:

   ```sh
   stat -c '%s' "$FIRST"/*.bin "$SECOND"/*.bin
   xxd -s 0xE8000 -l 16 "$FIRST"/*.bin
   xxd -s 0xE9000 -l 16 "$FIRST"/*.bin
   xxd -s 0xFF000 -l 16 "$FIRST"/*.bin
   ```

   Stop unless `stat` prints `1048576` twice, which is 1,048,576 bytes for each image. `0xE8000` begins with `55 AA AA 55`, and `0xFF000` is blank on this unit (Section 4.2 of `docs/research/hardware.md`). If the output for one of the other two ranges holds only `FF`, record it and tell the owner. Then go on, because this backup is still the best copy that exists. The output is unit data and stays out of the repository.

7. Copy both backups to each of the two storage devices, because `/tmp` may be emptied at the next restart of the computer. Keep each `.bin` with its `.json`, under a label that names the unit. Compute the SHA-256 of the copies. Stop if a copy differs.

8. Check that M-Flasher accepts the backup for a restore, without writing:

   ```sh
   m-flasher restore "$FIRST"/*.bin --keep-bootloader
   ```

   Never add `--yes`. If M-Flasher lists sectors and asks for confirmation, type `no`. Stop unless the output contains "Nothing to write". This step shows that the file is accepted. It does not prove that a write works.

9. Leave download mode. Confirm that V15 runs. Once it has started, the second command prints one line:

   ```sh
   m-flasher restart
   lsusb -d 4c4a:c755
   ```

   Stop if V15 does not start. Write nothing to the unit.

10. Enter download mode again as in step 2, and make a third backup:

    ```sh
    THIRD="$(mktemp -d /tmp/fm1-backup-XXXXXX)"
    m-flasher backup "$THIRD"
    stat -c '%s' "$THIRD"/*.bin
    ```

    Stop if the backup fails or the size is not `1048576`. List the sectors that changed since the first backup:

    ```sh
    cmp -l "$FIRST"/*.bin "$THIRD"/*.bin |
        awk '{ printf "0x%05X\n", int(($1 - 1) / 4096) * 4096 }' | uniq
    ```

    No output means that nothing changed. Stop at a change in the boot area or in unit data. A start of V15 may explain changes in `0x93000..0xE8000` and `0xEA000..0xFC000`, where it keeps its configuration and the user patches. Record any other change and ask the owner.

11. Install M-Bootloader in the same download mode session. The command shows its plan first. Type `yes` only if the plan names M-Bootloader for the FM-1 and no sector outside `0x00000..0x04000`:

    ```sh
    m-flasher bootloader
    ```

    If the command reports an error, follow Section 5.3 and do not restart the unit. Otherwise make a fourth backup and compare it with the third:

    ```sh
    FOURTH="$(mktemp -d /tmp/fm1-backup-XXXXXX)"
    m-flasher backup "$FOURTH"
    cmp -l "$THIRD"/*.bin "$FOURTH"/*.bin |
        awk '{ printf "0x%05X\n", int(($1 - 1) / 4096) * 4096 }' | uniq
    ```

    Stop if the output names a sector other than `0x00000`, `0x01000`, `0x02000`, and `0x03000`. Leave the unit on and tell the owner.

    Copy the third and the fourth backup to the second storage device too, and compare the SHA-256 of the copies as in step 7. The fourth is the only image that holds M-Bootloader.

12. Test REC. Run `m-flasher restart`, and confirm that V15 runs, as in step 9. Then the owner switches the unit off, and switches it on with REC held for about 3 s. The screen stays dark. Run the download mode check of step 2.

    If the check passes, run `m-flasher restart` and confirm again that V15 runs. The owner then writes the first part of the attestation (Section 8.2).

    Stop if V15 does not start or the check fails. Write nothing to the unit. Leave the backups where they are, in `/tmp` and on the two storage devices. Tell the owner that condition 2 of Section 5.1 is not met. The owner decides on a restore.

Backups never enter the repository, because they hold unit data and firmware of others.

The procedure needs no dongle. If the owner uses one for a damaged boot area, it connects D+, D-, and ground. Its 5 V line stays unconnected, because the unit runs on its battery. One working design also has pull-up resistors to 3.3 V on D+ and D-, so the wiring follows the instructions of the dongle that is used.

## 8. Build Gate

### 8.1. Checks

The recipes `just flash IMAGE` and `just flash-bootstrap` perform these checks and refuse to flash when one fails (`docs/design/flash-gate.md`). A check that cannot run counts as failed. Three checks are weaker than the table for now, and Section 5 of `docs/design/flash-gate.md` names them.

The recipe has two modes. The normal mode makes every check. The bootstrap mode serves only a bootstrap session, and Section 5.2 names the checks that it leaves out. In normal mode the recipe refuses a build whose core hash, dependency hash, or features are not in the attestation.

The origin "Owner" marks a condition of Section 5.1. The others are proposals.

| Check | Origin | How a machine checks it | What a machine cannot check yet |
| --- | --- | --- | --- |
| Two matching backups are stored | Owner | The recipe hashes both images and compares them with each other and with the attestation | That the backups come from this unit. The owner's label says so. |
| M-Bootloader is installed, and REC reaches download mode | Owner | The attestation holds the version of M-Bootloader and the date of the test | The test itself |
| The emulator tests pass | Owner | The recipe runs the package: it boots, answers MIDI, and plays sound with no fault. The sound is recorded from the USB audio output, or from the mix before the silence stage. `fm1-live --usb` records USB audio to the file that `FM1_USB_WAV` names, in its `--bench` and `--shot` modes. | Speed, and faults that only the chip shows |
| The recovery functions are present and work | Owner | Emulator tests trigger the watchdog and the failed-boot counter | Entry into download mode. The emulator ignores the core reset, and no model of the ROM's download mode was found. |
| The recovery core is the one proven on the unit | Proposal | The core hash and the dependency hash equal the attested ones, and the attestation names the date of each trigger in Section 5.2. Bootstrap mode leaves this check out. | The triggers themselves |
| The hashes cover all unsafe code | Proposal | The compiler reports each file with unsafe code, and Cargo each crate and feature. The recipe refuses a file or a crate that the hashes do not cover, in both modes, and a feature that the attestation does not name, in normal mode (Section 5.1 of `docs/design/flash-gate.md`). | Unsafe code from a macro of an outside crate, and a listed function that is safe only by its name |
| The parameters of the recovery core are right | Proposal | Read the three parameters from the package, and compare them with the table in Section 9.1. An audible build that is not a release build has the values of a test build. | - |
| The build comes from a clean commit and the pinned toolchain | Proposal | Compare with git, and compare versions and checksums | - |
| The package stays in the application area | Proposal | Parse the image and every declared resource, and refuse any address outside `0x04000..0xDC000` | - |
| The running firmware writes only the store | Proposal | Run the package on a 1 MiB image whose unused part holds a known pattern, exercise saving, and fail on any change outside the store. `fm1-live --flash FILE` writes the image back when it ends. | Code paths that the test does not reach. The allow-list of Section 9.2 covers those. |
| The flash routine refuses other addresses | Proposal | A test calls it for the boot area, for unit data, for `0xDC000`, and for the edges of the store. For a build with an empty list, the check is instead that the image holds neither the routine of `fm1` nor a direct constant that reaches the flash (Section 9.2). | Addresses that code computes. The row about unsafe code covers those. |
| The clock is 320 MHz, and only listed power registers are written | Proposal | The emulator runner logs the writes to the clock and power registers and compares them with the list in Section 5.2 of `docs/design/clock-and-status.md`. The word with the expected ticks in the package is 2,458. | The clock of the chip, which the firmware measures itself at each start, and writes in code that no scenario reaches |
| Test builds are silent at the analogue output | Proposal | The build-time switch is recorded with the package. A second recording, of the analogue output after the silence stage, holds only zeros. | - |
| An audible build is approved | Proposal | The recipe refuses an audible build unless the owner confirms it at the keyboard. The recording of the analogue output shows a muted start and stays below a fixed peak level. | That the owner is the one who confirms. Section 4 forbids an agent to do it. |
| The battery is charged | Proposal | The status message of the firmware (Section 4 of `docs/design/clock-and-status.md`) or its log shows a battery count of at least 565 just before the unit enters download mode. fm1-rust clears its low-battery warning at that count. With no recent reading, as on the first flash of a build of this project, the check passes only when the owner confirms at the keyboard that the battery is charged. | The level in download mode |
| A write from the Raspberry Pi 2 meets Section 5.4 | Proposal | On the Raspberry Pi 2, the recipe switches the 5 V of the USB ports off, and `uhubctl` shows it as off. After a wait of 15 s, the kernel log shows no further undervoltage event, and bits 0 to 3 of the value from `vcgencmd get_throttled` are clear. The process runs inside `tmux`, and its output is a terminal. Both backups are stored there, and their hashes equal the attested ones. | That the patched M-Flasher build made the backups there, that the load test of Section 5.4 took place after the power supply was changed, and that the voltage holds during the write |
| REC works on the unit before a release build | Proposal | The recipe refuses a release build unless the attestation holds the date of the REC trigger in the bootstrap session (Section 5.2), which M-Bootloader answers. A release build has no keep-alive timer, so REC is what remains when its USB fails. | The test itself |
| One unit is in download mode | Proposal | Count the devices | - |
| The package is the one that passed | Proposal | Compare its SHA-256 with the result of this run | - |

The emulator refuses an app-only package, because it has no boot area (Section 4 of `docs/research/rust-toolchain.md`). Where a check runs the package, the gate MUST therefore run a full image that contains the application of the exact package under test, or the application unpacked from that package (proposal). An application from a separate build does not count, because the package would then be untested.

The raw image that the build leaves behind does not count either. Gaps between load segments hold `0x00` in that image, and `0xFF` in a package from the packager of fm1-rust. The gate therefore also runs the emulator tests of `docs/design/recovery-core.md` on the image unpacked from the package. SAFE-17 still applies to the package itself: the recipe compares its SHA-256, and an agent flashes only that package.

One quiet recording does not prove that other notes and settings are quiet. The gate relies on the silent output for that, and not on the measured level.

### 8.2. Attestation

The attestation is a file that the owner writes and keeps outside the repository, where agents can read it. An agent MUST NOT write or change it, because it permits unattended flashing. Only this rule protects the file, because the agents' account could change it (Section 6.2 of `docs/design/flash-gate.md`). The file records facts, and it gives one standing permission. It is not an approval in the sense of Section 4.

The owner writes the first part after the first session:

- The SHA-256 of each backup, and the identifier of the flash chip.
- The version of M-Bootloader on the unit, and the date on which REC at power-on reached download mode.

The owner confirms the second part after a successful bootstrap session, whose stored results supply the hashes and the dates:

- The core hash and the dependency hash.
- The features of the build in that session.
- The date on which each function of Section 5.2 was triggered.
- The standing permission: agents may flash test builds that carry these two hashes, and no other features than these, to the application area unattended. The permission covers nothing else.

Without the first part, the recipe refuses to flash in either mode. Without a second part that matches the build, it flashes only in bootstrap mode. After each later bootstrap session that succeeds, the owner replaces the second part.

A recovery function that failed blocks every build with the same two hashes until the owner clears the stored failure with `just flash-forget-failure` (Section 7.2 of `docs/design/flash-gate.md`). An agent MUST NOT run this recipe, answer its questions, or delete or change the stored failures and proofs in another way, because they decide whether an attestation may be written.

Neither the attestation nor its values enter the repository.

### 8.3. Flashing

After the gate passes, the recipe runs these three commands. The paths are examples:

```sh
m-flasher firmware /tmp/build/vave-breaker.fwsc --backup-dir /tmp/backups
m-flasher firmware /tmp/build/vave-breaker.fwsc --backup-dir /tmp/backups --yes
m-flasher restart
```

Without `--yes`, the first command shows its plan and asks for a typed `yes`. It gets no input, so it writes nothing, and the recipe checks the plan (Section 8.2 of `docs/design/flash-gate.md`). The recipe may add the option to the second command because the gate has already checked every address. The third command runs only after the second has verified the write. On the Raspberry Pi 2, the recipe has to meet Section 5.4. M-Flasher saves another backup to the directory of `--backup-dir` before the first write of a session. That backup is unit data too.

## 9. Recovery Functions of the Firmware

Every image that an agent flashes contains these functions. The owner requires the watchdog, the failed-boot counter, and the USB recovery command. The rest and all details are proposals.

### 9.1. Recovery Core

One small recovery core holds everything that brings the unit back to download mode. This section states what it must do, and `docs/design/recovery-core.md` specifies how.

The core is linked on its own at a fixed address and calls no other code of the project. Its bytes are therefore the same in test, audible, and release builds, and one SHA-256, the core hash, identifies them.

- Watchdog: the core starts it before fm1-rust sets up the board, and feeds it only while the main loop, the audio path, and the USB poll all make progress.
- Failed-boot counter: the core raises it at each start and keeps it in RAM that is expected to survive a reset. After 3 failed starts, the next start enters download mode before audio, the screen, or CPU1 starts. So does the first start after a watchdog reset that lost the counter.
- USB recovery command: the core recognizes the `7D` message in an interrupt, so a stopped main loop does not block it.
- Keep-alive timer: when it is on, the core enters download mode after 5 minutes with no keep-alive message from the host. This covers a build whose USB fails while the audio and the main loop go on.
- Button: the core reads REC early in the start and enters download mode when it is held for 1 s.

Three parameters lie outside the core, at an address that the core reads, so they do not change the core hash. The gate checks them separately:

| Parameter | Meaning | Test build | Release build |
| --- | --- | --- | --- |
| `keep_alive_s` | Seconds with no keep-alive message until the core enters download mode. 0 turns the timer off. | 300 | 0 |
| `clear_after_s` | Seconds until the core clears the failed-boot counter | 30 | 30 |
| `clear_needs_exchange` | Whether clearing also needs one confirmed exchange with the host | On | Off |

Some code that the core depends on stays outside it, such as the USB driver. The dependency list, `scripts/recovery-dependencies.txt`, names each source file of this kind:

- The USB driver and the interrupt that polls it. If the driver comes from fm1-rust, the list names the files that pin its version.
- The code that starts the core, and the code that reports progress to it.
- The code of the status message, because the interrupt that polls USB uses its answer buffer.
- The code that sets the CPU clock (Section 9.3).
- The linker scripts that place the core and the parameters.
- The pins of the toolchain, and the scripts that install it and pass the compiler flags.
- The scripts that record what a build consists of, check that the hashes cover it, and compare the outside crates with the pinned ones.
- The dependency list itself and the scripts that compute the hash, so that nobody can shorten it unnoticed.

The Cargo manifests and `Cargo.lock` also decide what the compiler produces, but they change with every new crate and every lint. The dependency hash therefore covers a selection of them: the build profiles, the edition, the features, and the pinned source of each crate from outside the workspace. The selection leaves out only lints, the list of members, entries for the other crates of the workspace, and the profiles `dev` and `test`, which no flashed image uses. If the profile of the firmware inherited from one of these two, the selection would keep it.

The dependency hash is the SHA-256 over the hash of each listed file and this selection. `just recovery-inputs` prints what it covers. The script that computes the hash fails if a listed file of `vave-firmware` uses a module that is not on the list. `main.rs` is left out of this check, because it uses every module, and so is the emulator log, because no flashed image holds it. No crate of the workspace may name a crate below `fm1` as its own dependency, because safe functions there give access to every register, and the script fails if one does. When the hash changes, the build needs a new bootstrap session. The build ignores Cargo settings from outside the repository (Section 3.3 of `docs/design/device-toolchain.md`), because the hash would not show them.

`crates/vave-firmware/src/main.rs` is the listed file that will change most often, because it holds the main loop as well as the start of the core and the progress reports. A new feature SHOULD keep its code in files of its own, so that it needs no change there and no bootstrap session. This does not hold for code that the service interrupt uses, or for a file with unsafe code, which has to be on the list. The planned crate `vave-hal` joins the list as a whole, with each of its files.

The scripts that compute the hash and record the build are on the list. A change to them, such as the one for the flash driver, therefore has to be on `main` before the bootstrap session and not only before the second part of the attestation.

One effect stays outside both hashes. The linker optimizes the whole firmware at once, so a change in an unlisted file can change the machine code of the glue, while its source and the compiler stay the same. The emulator scenarios therefore run on each build.

Before the core resets the chip into download mode, it stops the audio output and the watchdog. A watchdog that survives the reset could restart the unit during a flash (Section 11). Section 8 of `docs/design/recovery-core.md` gives the steps, the order of the two resets, and the reasons.

fm1-rust has no failed-boot counter and no handler for the `7D` message, and its watchdog can only be started after the board is set up. This project therefore writes the recovery core itself.

Section 11 of `docs/design/recovery-core.md` lists the emulator tests and what they cannot show, above all the entry into download mode.

These functions do not cover a build that hangs before the core starts. M-Bootloader is expected to cover that, with a person who switches the unit off and on with REC held (inferred, Section 4.6 of `docs/research/device-safety.md`).

### 9.2. Flash Allow-List

The lowest-level erase and program routine holds a fixed list of writable ranges, set when the firmware is compiled. No caller can pass a different range. The list contains the store and nothing else, so the routine refuses the boot area, unit data, and everything from `0xDC000` up.

The proposed store is `0xC8000..0xDC000`, the 80 KiB for projects in Section 7.2 of `docs/design/architecture.md` (calculated). A build that saves nothing has an empty list and links no code that erases or programs flash. The gate refuses unsafe code in any file that the hashes do not cover, and a search for direct constants is a further net (Section 5.1 of `docs/design/flash-gate.md`).

M-Bootloader does not stop an application that erases the boot area. Such a build would remove the way back through REC, so this check and the allow-list protect M-Bootloader too.

fm1-rust checks addresses in its storage interface, but its low-level routine takes any address. The defaults of felucca-bsp allow writes over unit data. Neither replaces this list.

The list also refuses the erase that the `7F` message causes, so the firmware leaves out the update path of fm1-rust unless the owner lifts SAFE-14.

### 9.3. Clock

The firmware runs only at a CPU clock of 320 MHz, which it sets at start-up (SAFE-13). No call that sets the clock was found in fm1-rust, so this project has its own. Section 3 of `docs/design/clock-and-status.md` specifies it.

The code is not part of the recovery core. It runs directly after the core has started, so that the watchdog and the failed-boot counter catch a clock switch that hangs. It switches only from the state that the V15 bootloader leaves, which M-Bootloader 3.1 leaves too (inferred, Section 2.3 of `docs/research/hardware.md`), keeps the state of the V16 bootloader, and measures the clock in both cases. If the state is unknown or the check fails, the build stops, and after three such starts the unit enters download mode. A record in RAM then names the failed step. Its file is on the dependency list, so a change to it changes the dependency hash and needs a new bootstrap session. SAFE-13 applies to every flashed build, so a bootstrap session never uses a build without this code.

### 9.4. Analogue Output of Test Builds

The unit plays through its built-in speaker when nothing is in the jack (stated by sources, not tested here). A build-time switch, on in every test build, writes zeros into the I2S buffer as the last stage. USB audio carries the sound instead.

A build with the switch off is an audible build and not a test build. It applies a fixed limit to the gain. Agents never flash one unattended. The owner approves each audible build in the current session and is present.

Digital silence also silences the jack. No source shows a pin that mutes the speaker or disables its amplifier.

Turning down MASTER is no protection. The chip only reads its position, so it does nothing unless the firmware applies it.

## 10. Feedback for Agents

| Channel | Gives | State |
| --- | --- | --- |
| Emulator | Screen images, audio files, MIDI replies, faults | Available upstream |
| USB MIDI log | Text log, load figures, missed blocks, battery count | fm1-rust supports logging over it |
| USB MIDI control | Key, button, and encoder events for scripted tests, and the keep-alive | The firmware answers the keep-alive, and `vave-unit keep-alive` sends it. The events are to be written |
| Clock record in RAM | Why the clock switch refused to start the build, or the measured ticks of a normal start (Section 3.6 of `docs/design/clock-and-status.md`) | The firmware writes it, the RAM reader sends it in download mode, and `vave-unit records` decodes it |
| Status message over USB | The measured clock, the battery count, the raw supply flags, and the uptime (OD-35, Section 4 of `docs/design/clock-and-status.md`) | The firmware answers the request, and `vave-unit status` sends it |
| USB audio | A recording of the exact digital output before the silent last stage | fm1-rust supports stereo |
| Crash record | The cause of the last reset, kept in RAM and read at the next start | To be written |

USB audio lets an agent judge sound with nothing connected to the jack. While builds are flashed and tested, the recovery computer is the host for the USB channels. The emulator runs on an x86-64 computer, because it has no 32-bit ARM build (Section 4 of `docs/research/rust-toolchain.md`).

## 11. Open Questions

1. Does the patched M-Flasher build write a large application correctly? It has written one of 20 KiB correctly (Section 4.9 of `docs/research/device-safety.md`).
2. Does the USB key work after a watchdog reset? If it does, a dongle that stays connected could remove the need for a person.
3. Does the owner lift SAFE-14 by approving writes to `0xE0000..0xE5000`? The gate would then also have to check the `VM` record and the loader mark of the package.
4. Does a running watchdog survive the reset into download mode, and what does the ROM do with it? The unit stayed in download mode for minutes after the recovery core had stopped the watchdog, which speaks against one that still runs (inferred). The other part of this question is answered: the ROM reaches download mode after a reset at 320 MHz. Section 4.9 of `docs/research/device-safety.md` holds both results.
5. How long does the battery last with the 5 V off? The two counts in Section 8 of `docs/research/hardware.md` do not show it. The answer decides how long a session may be, and how often the unit has to charge while builds are tested.
6. Does the slide switch reset the chip while USB is connected?
7. Does the owner accept the dongle exception in SAFE-5, the addition to SAFE-6 with the conditions of Section 5.4, the rule there on the 5 V, SAFE-8 to SAFE-21, and with them the limits of 5 minutes, 30 s, and 3 failed starts? Section 13 of `docs/design/recovery-core.md` asks about the limits inside the core, and Section 6 of `docs/design/clock-and-status.md` about the stop at an unknown clock.
8. Does the owner accept that a new compiler version, or any other change to the toolchain pins or the compiler flags, needs a new bootstrap session? This project proposes it, because a new compiler can change the machine code of the glue while its source stays the same. The dependency hash already covers the pins and the flags (Section 9.1).
9. Does the owner accept the REC trigger of the bootstrap session as the proof that a release build needs, although it does not test the REC check of the recovery core? This project recommends it. M-Bootloader checks REC at every start, so the trigger proves that REC still reaches download mode with a build of this project installed. The core's own check stays as a fallback for a unit whose stock bootloader has been restored, and it is untested on the unit.
10. Does the way back to the stock bootloader work on this unit? Section 4.6 of `docs/research/device-safety.md` gives two commands, and neither has been tried.

## 12. Security Considerations

The threat here is mostly accident. An agent with access to a host can write to the unit, so the address check, the message list, and the gate belong in tools and not only in this document. An agent that runs M-Flasher directly bypasses the gate, and only the rules forbid that.

Download mode accepts commands from any connected host, and packages carry no signature. Physical access to the unit is outside the threat model. M-Flasher and its loader binary run with the user's rights on the recovery computer, and nobody here has audited them.

The host names, addresses, and accounts used to reach the hosts stay out of the repository.

## 13. References

- [RFC2119] Bradner, S., "Key words for use in RFCs to Indicate Requirement Levels", BCP 14, RFC 2119, March 1997, <https://www.rfc-editor.org/info/rfc2119>.
- [RFC8174] Leiba, B., "Ambiguity of Uppercase vs Lowercase in RFC 2119 Key Words", BCP 14, RFC 8174, May 2017, <https://www.rfc-editor.org/info/rfc8174>.

`docs/research/device-safety.md` lists the sources on the hardware and the tools.
