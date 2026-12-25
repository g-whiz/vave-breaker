# Flash Gate

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-24 |
| Applies to | The programs that package a build, check it, write it to the unit, and talk to the unit |

## Abstract

The flash gate turns a linked build into a package, checks that package, and writes it to the unit. The emulator checks run on the development computer. The Raspberry Pi 2 checks its own state, compares the hash of the package, and runs M-Flasher. This document specifies the programs, the attestation file, the settings outside the repository, the bootstrap mode, the host tool for messages, and the tests that need no unit.

## 1. Introduction

Everything in this document is a proposal, except where it cites an owner decision. `docs/design/device-access.md` holds the requirements: Section 5 the conditions, Section 6 the permissions, Section 8 the checks, and Section 9 the recovery functions. This document says how the programs of Section 3 meet them.

One run builds, checks, and writes. It exports the current commit with `git archive` into a new directory below `target/flash/`. Everything is built there with empty target directories, and the scripts of the export run the checks, so a stale result cannot let a package through. A run shares these things with earlier ones: the pinned device toolchain, the crates that `toolchain-install` fetched (Section 5.1), the Rust release and the Cargo settings of the user, which build `vave-unit` and the emulator runner, and a recent battery count.

This needs about 1.5 minutes more than a build in the worktree. A build there is not safe, because Cargo compares the times of files and keeps two target directories for the image and for the lint. This project tried it on 2026-12-24: flash code in `tone.rs`, a build that was interrupted before the lint, and the old file put back with its old time. The next build in the worktree kept the image with the flash code, and its record showed none.

## 2. Terminology

Section 3 of `docs/design/device-access.md` defines the unit, download mode, the kinds of build, bootstrap session, and attestation. Section 2 of `docs/design/device-toolchain.md` defines the runner and the raw image.

- gate: The programs of Section 3 that decide whether a package may be written.
- package: A `.fwsc` file, the format that M-Flasher installs.
- development computer: The x86-64 computer with the device toolchain.
- plan: The list of sectors that M-Flasher prints before it writes.
- write marker: A file on the Raspberry Pi 2 that exists while a write is incomplete (Section 8.3).

## 3. Programs

| Program | Language | Runs on | Task |
| --- | --- | --- | --- |
| `scripts/device-package` | Shell | Development computer | Makes the package (Section 4) |
| `scripts/check-package` | Shell | Development computer | Compares the application in the package with the linked file (Section 4.3) |
| `scripts/build-record`, `scripts/expand-crate`, and `scripts/check-build-record` | Python | Development computer | Record what a build consists of, and refuse what the two hashes do not cover (Section 5.1) |
| `scripts/check-crates` | Python | Development computer | Compares the files of the outside crates with the pinned ones (Section 5.1) |
| `scripts/flash-gate` | Shell | Development computer | Runs the checks in order, copies the files to the Raspberry Pi 2, and starts the write |
| `scripts/flash-confirm` | Shell | Development computer | Asks the owner at the keyboard (Section 7) |
| `scripts/flash-attest` | Shell | Development computer | Writes the attestation from the results on the Raspberry Pi 2 and the owner's answers (Section 6.2) |
| `scripts/flash-forget-failure` | Shell | Development computer | Clears a stored failure of a recovery function for the owner (Section 7.2) |
| `scripts/flash-unit` | Shell | Raspberry Pi 2 | Checks that computer, runs M-Flasher (Section 8), proves the recovery functions (Section 7.2), and runs the timing program (Section 8 of `docs/design/ram-timing.md`) |
| Check `package` of `tools/vave-emulator-runner` | Rust | Development computer | Parses the package and extracts the application |
| `crates/vave-unit` | Rust | Raspberry Pi 2 | Sends messages, and decodes answers and records (Section 9) |
| `tools/ram-reader/` | Assembly | The unit, from RAM | Answers reads of the records (Section 10) |

`scripts/flash-common.bash` holds what `flash-gate`, `flash-confirm`, `flash-attest`, and `flash-forget-failure` share. The scripts call the Raspberry Pi 2 the recovery computer. The recipes are `flash-check IMAGE`, `flash IMAGE`, `flash-bootstrap`, `flash-repeat`, `flash-attest`, `flash-forget-failure`, `unit-power on|off`, `unit COMMAND`, `unit-restart`, `unit-prove NAME`, and `unit-timing LEVEL`.

`flash-check` makes only the checks of the build and the package, and it prints the two hashes of the recovery core and the features. It contacts neither the Raspberry Pi 2 nor the unit, and it reads neither the settings nor the attestation, so that it also works before a bootstrap session.

`IMAGE` is `vave-firmware-test` or `vave-firmware`. The gate refuses every other image, because the emulator log writes to a register that reports faults on the chip.

## 4. Package

### 4.1. Making It

The packager is `fm1-cli` of fm1-rust, at the revision that pins `fm1`. Its source is in the git checkout of the device toolchain, but its dependencies are not. `toolchain-install` therefore builds it too, with `--locked`, and with `--no-default-features` to leave out its USB commands.

The only input is the linked file `target/device/IMAGE.elf`. The packager writes a `.bin` and a `.fwsc` beside its input and would replace the raw image, so `scripts/device-package` first copies the file to a directory of its own. The program is called `fm1`, and the script runs this command:

```sh
fm1 package /tmp/package/vave-firmware-test.elf --app-only --product-id FM-1_902
```

M-Flasher installs a package only if the identity names the connected model before the underscore [MF-OPS]. The release build has the identity `FM-1_901`, the default of the packager, and the test build has `FM-1_902`. M-Flasher prints the identity in its plan, so the plan shows which build it would write. The SHA-256 of the package stays the check that decides (Section 8.2).

With `--app-only`, the packager refuses an application that reaches beyond physical `0x93000` and a file with separate assets [CLI-RUN]. A later build with samples needs another option and a change to this section.

### 4.2. Content

The package holds a header with the identity, and one entry, `flash.bin`. It has no resource, no `VM` or `USR` record, and no signature. In `flash.bin`, `0x00000..0x04000` holds only `FF` in place of the boot area. The records `app_area_head` and `app.bin` start at `0x04000`, and the application starts at `0x04120`. Both are scrambled with the chip key `0x980F`, and the end is filled to a whole sector [CLI-FWSC].

M-Flasher takes only the part from `0x04000` to the end of `flash.bin`, and writes the sectors that differ. Its command `firmware` never writes the boot area. Before the first write it saves a backup [MF-OPS].

No vendor code is in the package. The program `fm1` itself embeds the first 16 KiB of stock V15, which it uses only with `--firmware-hub` [CLI-HUB]. The gate never passes that option. The program stays in `.toolchain/` and the package in `target/`, which git ignores, and `.gitignore` also has the entry `*.fwsc`.

### 4.3. Unpacking and Running It

The runner has the check `package PACKAGE OUTPUT`. Its parser shares no code with `fm1-cli`, because an error in the packager would otherwise pass its own check. The parser of fm1-emu does not fit, because it needs a boot area [EMU-FWSC].

The check accepts only the shape of Section 4.2, and it accounts for every byte: a byte belongs to the application, or it has the one value that the format allows there. It refuses a second entry, a further record, a wrong CRC, a boot area with a byte other than `FF`, and an image that ends beyond `0xDC000` or inside a sector. It accepts only the two identities of Section 4.1. It also refuses an application that holds the address of the log register, because only an image for the emulator writes there.

The check prints the identity and the written range, and it extracts the application. `flash-gate` refuses with `the package names another build` if the identity is not that of the requested image.

`scripts/check-package` also compares the application with the linked file. The packager fills the gaps between load segments with `FF`, but the linker leaves zeros between the sections inside one segment. No single value of `llvm-objcopy --gap-fill` therefore gives the bytes of the package.

The script extracts the linked file twice, with `0x00` and with `0xFF` in the gaps. It refuses an application of another length or with a byte that differs from both extracts. Each byte of a section must then be equal, and a byte in a gap is one of the two fill values. The checks that read the linked file therefore hold for the package too.

`just device-package IMAGE` builds, packs, and checks one image. It leaves the package and its application in `target/device/package/` only if the check passes, and it removes an earlier package of either image first.

Every emulator check then runs on the extracted application, with all recovery and clock scenarios. These need a release build and a test build. The one that is not packaged takes part as a raw image, so no second package exists that someone could flash by mistake.

## 5. Checks

The rows are those of Section 8.1 of `docs/design/device-access.md`, in the same order, with one more for the pinned crates. "Dev" is the development computer, and "Pi" is the Raspberry Pi 2. Each message follows `refused: `, and the program then exits with status 1. A check also refuses if its program is missing or fails for another reason.

| Check | Where, and which program | Message |
| --- | --- | --- |
| Two backups | Pi, `flash-unit` hashes both files. `flash-gate` passes the attested values. | `backup N does not match the attestation` |
| M-Bootloader and REC | Dev, `flash-gate` | `the attestation names no M-Bootloader test` |
| Emulator tests | Dev, runner: `tone`, `silence`, and `recovery` | `the emulator check NAME failed` |
| Recovery functions | Dev, runner: `recovery` | `the emulator check recovery failed` |
| Proven recovery core | Dev, `recovery-hashes` and `flash-gate`, not in bootstrap mode | `the core hash is not attested`, `the dependency hash is not attested`, or `no date for FUNCTION` |
| Covered code | Dev, `check-build-record`, in every mode | `the recovery hashes do not cover the build`, or `the features of the build cannot be read` |
| Features | Dev, `flash-gate`, the kind in every mode and the attested ones not in bootstrap mode | `the features are not those of IMAGE`, or `the feature NAME is not attested` |
| Parameters | Dev, runner: `recovery-block` | `the parameters are not those of this build` |
| Clean commit and toolchain | Dev, `flash-gate` with git and `device-toolchain.bash` | `the worktree has changes`, `the commit cannot be exported`, or `the pinned toolchain cannot be used` |
| Pinned crates | Dev, `check-crates`, in every mode and before `unit-timing` | `a crate is not the pinned one` |
| Application area | Dev, runner: `package`. Pi, `flash-unit` with the plan. | `the package writes outside 0x04000..0xDC000` |
| Only the store is written | Dev, runner: `recovery` compares the flash after each scenario | `the image wrote to flash` |
| Flash routine | Dev, `check-flash-code` | `the image holds flash code` |
| 320 MHz | Dev, runner: `recovery` and `recovery-block`, and `check-clock-code` | `the clock check failed` |
| Silent test build | Dev, runner: `silence` | `the analogue output is not silent` |
| Audible build | Dev, runner: `tone`, then `flash-confirm` | `an audible build needs the owner at a terminal` |
| Battery | Pi, `vave-unit status`, or the owner's answer from `flash-confirm` | `the battery count is below 565` or `no battery count from the last 10 minutes`, each with the last count and its age |
| Conditions of the Raspberry Pi 2 | Pi, `flash-unit` | `undervoltage since the 5 V was switched off`, `undervoltage now`, `the 5 V is still on`, or `not in tmux with a terminal` |
| REC before a release build | Dev, `flash-gate` | `no date for the REC trigger` |
| One unit | Pi, `flash-unit` with `lsusb` and `m-flasher find` | `found N units in download mode, expected 1` |
| Same package | Pi, `flash-unit` with `sha256sum` | `the package is not the one that passed` |

On the Raspberry Pi 2, the errors that programs print go to a file of the attempt. A refusal there shows the last five lines of that file and the directory of the attempt. If the unit is in download mode, it also shows the next step, `just unit-restart`.

Three rows are weaker than the requirement for now. A test build is silent and the firmware has no USB audio, so `tone` runs on the release build of the same commit instead. The firmware saves nothing, so the flash code check and the unchanged flash replace the test with a known pattern until a build has a store. The toolchain archives are checked when they are unpacked, and nothing checks the unpacked compiler, standard library, LLVM tools, Cargo, and packager again.

The age limit of 10 minutes is a choice of this project.

The row "One unit" includes a wait. If `lsusb` shows exactly one unit, `flash-unit` waits up to about 15 s until M-Flasher lists it, and only then counts. M-Flasher finds a unit through a device that Linux makes about 1 s after the unit appears on USB (Section 4.9 of `docs/research/device-safety.md`). Two units refuse at once. The check directly before the write does not wait, because a unit that vanished after the plan may have started again.

The unit charges between sessions with the 5 V of the USB ports on, and that always logs undervoltage on this Raspberry Pi 2 (measured by this project on 2026-12-22). `flash-unit` therefore switches the 5 V off itself, waits 15 s, and counts undervoltage events only after that (step 1 of Section 8.2).

The kernel log of that computer reports the start of an event as `Undervoltage detected!` and its end as `Voltage normalised`. The account that runs `flash-unit` reads this log without `sudo`.

### 5.1. What the Hashes Must Cover

An attestation speaks of two hashes, and the emulator checks run for a limited time. Code that no hash covers and that acts late would therefore pass both. This project tried it on 2026-12-24. Code in `tone.rs`, which is not on the dependency list, erased a sector of the store after 2,000,000,000 blocks of audio. Both hashes stayed the same, and every check of the gate at that time accepted the image.

Safe Rust cannot reach a register, except through the safe functions of the crates below `fm1`. The gate therefore refuses a build unless its unsafe code and its access to these crates are covered:

| Part of the build | Rule | Checked by |
| --- | --- | --- |
| Unsafe code of the workspace | It involves only files on the dependency list. For a macro of the workspace, that means the file of the macro and each file in which it is used. For a macro of an outside crate, it means the file in which it is used. | `check-build-record` |
| Nightly features of the workspace | A file that turns one on is on the dependency list. The build allows all of them, and some, such as `custom_mir`, write to memory without unsafe code. | `check-build-record` |
| Crates from outside the workspace | Each one, with its version, features, and checksum or revision, is in the dependency hash, whether or not it holds unsafe code. A new crate or another version changes the hash. | `recovery-build-inputs`, and `check-build-record` compares the crates that Cargo compiled |
| Files of these crates | They are the ones that `Cargo.lock` pins, for the emulator runner too. Cargo compares a crate with its checksum only when it unpacks it. | `check-crates` |
| Settings of Cargo | `CARGO_HOME` of the toolchain holds no `config` or `config.toml`, which could name other crates or another profile. | `device-toolchain.bash`, for every build |
| Access to the crates below `fm1`, such as `wl82-pac` | No crate of the workspace names one as its own dependency, and only `vave-firmware` names `fm1`. | `recovery-build-inputs`, which gives no hash otherwise |
| Build scripts and procedural macros of the workspace | A build script is on the dependency list, and there is no procedural macro. | `check-build-record` |
| Features | The image names those that Cargo turned on, and the attestation names each one. | `check-build-record` and `flash-gate` |
| Recovery core | The core hash covers its bytes. | `recovery-hashes` |

`device-build` writes `target/device/IMAGE.record` from the JSON messages of Cargo. After the build of the image, it lets the compiler check the same code once more with `--force-warn=unsafe_code` and `--force-warn=unstable_features`. The lint `unsafe_code` then reports each place, also below an `#[expect]`, and it covers `global_asm!`, `no_mangle`, and `link_section`. The image itself is built without this option, because the option turns the error for unexpected unsafe code into a warning. The rejected alternative was a search of the source text, which macros and other spellings escape.

The lint does not report unsafe code that a macro of an outside crate brings into a file (tried by this project). In the same run, `expand-crate` therefore lets the compiler expand the macros of each crate of the workspace with `-Zunpretty=expanded`, and it looks for `unsafe` and for the attributes and the macro that place code or symbols. It names the file of the module and the files of all modules around it, and each of them has to be on the dependency list. The expanded text does not show whether a module had a file of its own, so a guess could name the wrong one. It also refuses a `#[path]` that it cannot follow. Two forms do not count, because the derives of the standard library write them, and source text needs a nightly feature for them: the marker `TrivialClone`, and an arm that cannot be reached.

`check-crates` compares each file of an outside crate. For a crate of the registry, the archive must have the checksum of the lock file, and the unpacked files must be those of the archive. For a git checkout, each file must have the hash that the pinned revision names. An added file counts as a change, because Cargo would run a new `build.rs`.

The build script of `vave-firmware` writes the names of the features into the image, as `VBFL` and up to 92 characters from `0x02000320` on. `check-build-record` compares them with the record. Because the package holds the bytes of the linked file (Section 4.3), a package tells its features too.

`check-flash-code` is a further net and no proof. It finds the storage routine of `fm1` and direct constants: an address of a register of SPI0 (`0x11C00..0x11D00`) or of the flash controller (`0x40200..0x40400`) in an instruction or in an aligned word, if it is divisible by 4, and a direct call or jump out of the image. It does not find an address that code computes, also not from a base and an offset. No source gives the addresses of the functions of the ROM that write flash, so it cannot look for them, and it finds only a direct call.

These gaps remain:

- A listed file can offer a safe function that does something unsafe, or turn on a nightly feature for its whole crate. Its text is in the hash, so the owner's session covers it, but a new use of it in another file changes no hash. A review has to look at this.
- A fault in the compiler, or a fault of listed unsafe code that safe code triggers, can write anywhere.

These programs of the gate are on no hash, so a change to one of them needs no new session, and a review has to look at it:

- `flash-gate` with `flash-common.bash`, which decides which checks run.
- `check-flash-code` and `flash-constants`.
- The emulator runner in `tools/vave-emulator-runner/` with the script `emulator-runner`.
- `check-clock-code`, `device-package`, and `check-package`.
- What runs on the Raspberry Pi 2, and `flash-confirm`, `flash-attest`, and `flash-forget-failure`.

`build-record`, `expand-crate`, `check-build-record`, `check-crates`, `device-build`, `recovery-hashes`, and `recovery-build-inputs` are on the dependency list themselves. A change to one of them after a bootstrap session makes a new session necessary. Changes of these programs that are known to be needed therefore have to be on `main` before a session.

## 6. Files Outside the Repository

### 6.1. Settings

The repository is public, so host names and paths are in the file `vave-breaker/device.conf` below `XDG_CONFIG_HOME`, or below `~/.config` if that variable is not set. Each line has the form `name = value`. All of these names are required:

- `host`: the name for `ssh`.
- `host_directory`: a work directory that survives a restart.
- `host_backup_1` and `host_backup_2`: the two backups.
- `host_backup_directory`: the directory for automatic backups.
- `host_m_flasher` and `m_flasher_sha256`: M-Flasher and its SHA-256.
- `uhubctl_location` and `uhubctl_port`: the hub and the port that switch the 5 V, `1-1` and `2` on the Raspberry Pi 2.
- `attestation`: the path of the file of Section 6.2.

A missing file refuses with its path and the list of names. A missing, empty, repeated, or unknown name refuses, for example with `the setting host is missing`, and there are no defaults.

The scripts never execute the file. A value may hold only letters, digits, and `. _ / @ -`, because it becomes part of a command for `ssh`. Paths are absolute, `host` does not start with a hyphen, and the attestation lies outside the repository.

### 6.2. Attestation

The attestation is a text file in the same format. Section 8.2 of `docs/design/device-access.md` says what each part records. Hashes have 64 hexadecimal digits, and dates have the form 2026-01-31.

- Part 1: `backup_1_sha256`, `backup_2_sha256`, `flash_chip` and `m_bootloader_version` as M-Flasher prints them, and the date `rec_at_power_on`.
- Part 2: `core_hash`, `dependency_hash`, `features` with the names of the features of the build in the session, separated by commas, `watchdog`, `failed_boot_counter`, `usb_recovery_command`, `keep_alive_timer`, and `rec_button`, which are the dates of the proofs of Section 7.2, and `permission` with the text `unattended flashing of test builds with these hashes`.

The gate accepts the first part alone or both parts. It refuses an incomplete part, an unknown name, a date in the future, and any other text for the permission.

The owner writes the file by running `just flash-attest`, which collects every value that a program can supply:

- The SHA-256 of the backups comes from the Raspberry Pi 2, which compares the two files first.
- The flash chip and the version of M-Bootloader come from the output of `m-flasher info`, so nobody types them. If one unit is in download mode, the recipe waits until M-Flasher lists it (Section 5), switches the 5 V off, runs that command, and stores its output in `host_directory`. Otherwise it uses the stored output, and it refuses if there is none.
- The owner types the date `rec_at_power_on`. If the current attestation names the same chip and the same M-Bootloader, its date is used.
- The two hashes, the features, and the five dates of the second part come from the proofs of Section 7.2. The recipe refuses if a proof is missing, if a function has failed with these hashes, or if the proofs differ in their commit or their hashes. It also needs a clean worktree, builds the current commit, and refuses with `the current commit has another recovery core than the bootstrap session` if the hashes differ.

The recipe asks whether to add the second part. It then shows the whole file, with the commit of the bootstrap session, before it asks whether to write it, and it asks once more before it replaces an attestation. If the owner answers `no` to the question about the second part, the new file holds the first part alone, so the permission ends.

The file has mode 0444, and the gate refuses another mode. The recipe reads the answers from the keyboard in the same way as `flash-confirm` (Section 7).

The file is a plain file. File ownership cannot protect it, because the agents' account has administrator rights on both computers. The rule that agents never write it (Section 8.2 of `docs/design/device-access.md`) protects it, which fits the threat model of an accident (Section 13).

## 7. Modes and the Owner's Confirmation

### 7.1. Questions

`just flash IMAGE` is the normal mode, and `just flash-bootstrap` is the bootstrap mode, which takes only the test build. It leaves out the row "Proven recovery core", as Section 5.2 of `docs/design/device-access.md` allows, and nothing else. A build with a feature that no session has seen gets its entry in this way, so the owner sees the names of the features before the answer.

After the checks on the development computer, `flash-confirm` shows the commit, the kind of build, the features, the written range, and the SHA-256 of the package. The owner then answers in this order, and any other answer refuses:

1. The first eight digits of this SHA-256.
2. `yes`, to confirm that they are at the unit and approve this flash.
3. `yes`, to confirm that nothing except the USB cable is connected to the unit.
4. Only without a recent battery count, as with stock V15: `yes`, to confirm that the battery is charged.

The normal mode asks the same for an audible build. For a test build it asks only about the battery, and only if a recent count is missing. The battery question shows the last stored count and its age, so an old low count is visible. A recent count below 565 refuses, and no answer replaces it.

The script reads `/dev/tty` and ignores standard input, so a pipe cannot answer, and a shell without a controlling terminal refuses. This assumes that the shell tool of an agent has no such terminal. The script also refuses inside `tmux`, `screen`, and `herdr`, because another process can type into them, and it asks for a plain terminal window.

The script discards what was typed before a question appears. No option or environment variable replaces an answer. An agent that opens a pseudo-terminal on purpose can still answer. SAFE-16 forbids that, and no program here can detect it.

### 7.2. Bootstrap Session

`just unit-prove NAME` triggers one function of Section 5.2 of `docs/design/device-access.md` and checks the result without a person. An agent may run it during the session while the owner is present. `flash-unit` runs `vave-unit prove NAME`, which decides whether the unit did what it must do, and then checks the boot record where the unit ended in download mode:

| `NAME` | Trigger | Proof |
| --- | --- | --- |
| `watchdog` | The command that stops the main loop, once the count is 0 | Within 60 s the unit answers after a new start. P33 register `0x12` names the watchdog, and the count in the boot record is 1. |
| `failed-starts` | The command that makes the next three starts fail, once the count is 0 | The unit is in download mode within 90 s, with reason 2 in the boot record |
| `usb-recovery` | The command that holds the main loop for 4 s, and 200 ms later the `7D` message | The unit leaves USB before the 4 s are over, and it is in download mode within 20 s after them, with reason 1 |
| `keep-alive` | No message after the one that the program sends at the start | The unit leaves USB 300 s after that message, with a tolerance of 10 s on both sides. It is in download mode within 20 s after it left, with reason 3. |
| `rec` | A person switches the unit off, holds REC, and switches it on, once the count is 0 | The unit leaves USB within 240 s and is in download mode within 60 s after it left. The boot record is lost, or it is unchanged, with the same reason as before and the count 0. |

- The limits are choices of this project. The 240 s for `rec` are below the 300 s after which the keep-alive timer would also lead to download mode, and the program sends a keep-alive message at the start.
- The limits are those of `vave-unit` and end when the unit appears on USB. The wait for M-Flasher (Section 5) comes after them and does not extend them. If the script then cannot read the records, it tries once more after 1 s.
- The steps `watchdog`, `failed-starts`, and `rec` first send keep-alive messages until the count is 0, which takes up to 30 s after a start. A test build clears the count only when 30 s have passed and it has answered such a message (Section 6 of `docs/design/recovery-core.md`). The first answer can therefore show a count that changes right after it, and a comparison with that count would be wrong.
- REC at power-on reaches download mode through M-Bootloader, which starts no code of this project. The boot record then stays as it was, or the RAM loses it while the unit is off. Any other change of the record in the step `rec` comes from a start of the firmware or from the core, so it is no proof. Four quick starts without REC also lead to download mode, but through the core, which stores reason 2.
- If the record already holds reason 2, 4, 5, or 6 before the step `rec`, an unchanged record could not show whether the core stored that reason again. `vave-unit` then refuses before the action, and `usb-recovery` or `keep-alive` has to come first. Reasons 1 and 3 need a message or 300 s, so starts without REC cannot give them. In the order of the steps below, the reason is 3.
- The core still answers while the main loop is stopped. An answer therefore counts as one of a new start only after the unit has left USB, or after its uptime has gone back.
- The count of 1 after the reset shows that the RAM kept the record. The core enters download mode at once if a watchdog reset leaves no valid record.
- The output of the watchdog step holds both reset causes and the count, before and after the reset. Section 4.9 of `docs/research/device-safety.md` holds the first measurements.
- `watchdog` comes first, and the other names refuse without its proof.
- Every name refuses unless the last write was a verified write of a bootstrap session. Any later write ends this as soon as it starts, and a new bootstrap session deletes the proofs of the one before.
- The recipe switches the 5 V off, ends the `tmux` session that sends keep-alive messages, and refuses while a write is incomplete. It also refuses while `just unit keep-alive` runs elsewhere. If the connection of that command has ended, its program ends by itself within 60 s.
- The recipe builds and copies nothing. It runs `flash-unit`, `vave-unit`, and the RAM reader from the run directory of the bootstrap session on the Raspberry Pi 2. `just flash-bootstrap` copied them there after its checks, and the file `bootstrap` holds the SHA-256 of each. The recipe compares all three before it triggers anything, and it refuses if one has changed.
- A commit, an edit, or a build in the worktree therefore cannot change what a step does on the Raspberry Pi 2 or what counts as a proof. `just unit-restart` and `just unit-power` do not touch these programs either. Three things from outside the session still have an effect. `flash-gate` in the worktree starts the step and asks for the path of the session's programs, so an edit there can keep a step from starting. The settings file names the computer and M-Flasher. `just unit-restart` uses the programs of the worktree, but it stores no proof.
- The check does not depend on the SSH connection. If the connection ends, the check goes on, and its result counts.
- A proof is a file in `host_directory` with the commit, the two hashes, the features, the date, and the directory with the output. After the four steps that end in download mode, the recipe restarts the unit.

If there is no proof, the recipe distinguishes three cases:

- The function failed. The unit did not reset, did not reach download mode in time, or reported a wrong cause or count. This includes a count that does not return to 0 within 60 s before the trigger of `watchdog`, `failed-starts`, or `rec`, because the core has to clear it after a completed exchange. The watchdog step also fails if it ends in download mode. A unit in download mode that M-Flasher does not list within the wait of Section 5, or a second unit, counts as a failure too. The message is `NAME is not proven` with the reason, and the session ends.
- The check could not be made, because nothing had triggered the function yet. Examples are a unit that was not found, a unit that disappeared before the trigger, a program that did not start, a boot record that could not show whether REC works, and a person who did not switch the unit off. The message is `the check of NAME could not be made, so nothing is stored, and it can be repeated`. If the unit is in download mode, `just unit-restart` comes first.
- REC was not held. In the step `rec` the unit left USB and started its firmware normally, which means that it stayed on USB for 5 s, or until the 60 s were over. It also counts as such a start if the unit reached download mode but the count in the boot record is not 0. The message is `the unit started normally, so REC was not held`, with the number of the attempt and the attempts that are left. The recipe tells the person to repeat the step, and to keep REC held for about 3 s after switching the unit on. Such a start is counted but not stored as a failure, because it cannot give a false proof, and `flash-attest` refuses without the proof. The third such start in a session counts as a failed function.

If the unit does not come back on USB in the step `rec`, the function counts as failed at once. The message gives the steps of Section 5.2 of `docs/design/device-access.md`: leave everything connected, then switch the unit off, hold REC, and switch it on, once. If the unit still does not appear on USB, stop, and do not try anything else.

If it is unclear which case applies, the function counts as failed. This covers every error after the trigger, such as a boot record that cannot be read in two attempts, and an end of the script that nobody expected. The script therefore stores the failure before the trigger and removes it only after a proof or in the last two cases. If it cannot store the failure, for example on a full disk, it refuses and triggers nothing.

A failure is a file in `host_directory` whose name holds the two hashes. While it exists, `unit-prove` refuses every further step for these hashes, `flash-attest` refuses the second part, and `flash-unit` refuses to write a build that has them. Only the one repetition of an incomplete write stays possible. A corrected build has another hash and needs a new bootstrap session.

Only the owner can clear a stored failure, by running `just flash-forget-failure`. This is for a failure that something else caused, such as a program that broke off. Agents never run it (Section 8.2 of `docs/design/device-access.md`). The recipe reads the answers in the same way as `flash-confirm` (Section 7.1), and it has these steps:

1. It shows every stored failure with its code, the function, the reason, the time, and the commit. It warns that the recovery function may really be broken.
2. The owner types the code of one failure, which is the start of the SHA-256 of its file, and then `yes`.
3. It deletes the failure, all proofs of the same build, and the note that this build is on the unit in a bootstrap session. The whole session then starts again with `just flash-bootstrap`.

The session has these steps. The owner does steps 1 to 4, 9, and 10, and an agent may run the others:

1. Switch the unit off. Hold REC, switch the unit on, and keep REC held for about 3 s. The screen stays dark, and the unit is now in download mode.
2. Run `just flash-attest` in a plain terminal window, and answer its questions in this order. It ends with a line that starts with `flash-attest: wrote`.
   1. If it asks for the date of the REC test, type it in the form 2026-01-31.
   2. Type `no` when it asks about the second part.
   3. Read the file that it shows. Type `yes` if every line is true.
3. Run `just flash-bootstrap` in a plain terminal window. After the checks it shows the build and the SHA-256 of the package, and it asks these questions:
   1. Type the first eight digits of the SHA-256.
   2. Type `yes` if you are at the unit and approve this flash.
   3. Type `yes` if nothing except the USB cable is connected to the unit.
   4. If it asks about the battery, because there is no recent count, type `yes` only if the battery is charged.
4. Stay at the unit, and wait for the line `done: the package is written and the unit answers`.
5. Run `just unit-prove watchdog`. Wait for the line that ends with `watchdog is proven`.
6. Run `just unit-prove failed-starts`. Wait for `failed-starts is proven` and then `the unit answers`.
7. Run `just unit-prove usb-recovery`. Wait for `usb-recovery is proven` and then `the unit answers`.
8. Run `just unit-prove keep-alive`, which takes 5 minutes. Wait for `keep-alive is proven` and then `the unit answers`.
9. Run `just unit-prove rec`, or let the agent start it.
   1. Wait for the line that starts with `action`. Then switch the unit off within 240 s.
   2. Within 60 s after that, hold REC, switch the unit on, and keep REC held for about 3 s. Then release REC. The script soon restarts the unit, and a unit that starts while REC is still held enters download mode again.
   3. Wait for `rec is proven` and then `the unit answers`.
10. Run `just flash-attest` again in a plain terminal window, and answer its questions in this order. It ends with a line that starts with `flash-attest: wrote`.
    1. Type `yes` when it asks about the second part.
    2. Compare the file that it shows with the results of the session. Type `yes` if every line is true and you give the permission that the file names.
    3. Type `yes` to replace the current attestation.

If a step does not end as described, its message says what to do next:

| Step | Message | What to do |
| --- | --- | --- |
| 2, 3, 5 to 10 | Starts with `refused:` | The step wrote nothing and triggered nothing. Do what the message says, then repeat the step. If the message says that a function `has failed on the unit`, stop, because the session has ended. |
| 3 and 4 | Starts with `failed:` or `unknown:` | Leave the unit switched on and connected, and do not restart it. Follow the lines that the recipe prints (Section 8.3). |
| 5 to 9 | `the check of NAME could not be made` | Nothing is stored, and the proofs of the earlier steps stay. If the message names `just unit-restart`, run it first. If it asks for another proof before `rec`, repeat that step. Then repeat the step that ended. |
| 5 to 9 | `NAME is not proven` | The session ends. Do no further step, except the ones that the message names for a unit that did not come back in step 9. |
| 9 | `rec is proven, but the firmware did not start and the unit is in download mode` | The proof is stored. If REC was still held when the script restarted the unit, release it and run `just unit-restart`. After `the unit answers`, go on with step 10. If REC was not held, or if the restart fails, follow the next row. |
| 5 to 9 | `NAME is proven, but`, in any other case | The proof is stored, but the unit did not start again. Do no further step, and leave the unit as it is until the cause is known. |
| 5 to 9 | `the connection ended` | The check goes on alone on the Raspberry Pi 2, and its result counts. Repeat the same command in a few minutes. Until the check has ended, the command refuses with `another session uses the unit`. |
| 9 | `the unit started normally, so REC was not held` | Repeat step 9, and hold REC before you switch the unit on. The third such start ends the session. |

Between the steps the unit gets no keep-alive messages except those that `unit-prove` sends. If a pause is longer than 300 s, the unit enters download mode. Run `just unit-restart` to start the build again, and wait for `the unit answers`.

The unit charges only while the 5 V of the USB ports is on. Steps 2, 3, and 5 to 9 switch it off, and no step switches it on, so the unit runs on its battery from step 2 on. To charge the unit during a pause or after step 10, run `just unit-power on`. The next step that needs the 5 V off switches it off again.

## 8. Write

### 8.1. Handover

`flash-gate` copies the package, `flash-unit`, `vave-unit`, the RAM reader, and a list of expected values to a new directory on the Raspberry Pi 2 with `scp`. The programs come from the export of the commit, and it compares the worktree with the commit once more before the copy, because whoever changed it meanwhile probably does not mean this commit. The list holds the commit, the two hashes, the features, the identity and the SHA-256 of the package, the end of the written range, the attested values, the mode, and the answer about the battery.

The script then starts `flash-unit` in a new `tmux` session through `ssh` and polls for a result file. A dropped connection ends only the polling, because `tmux` sessions on the Raspberry Pi 2 survived the end of the SSH session in a test by this project on 2026-12-22.

The polling ends after 20 minutes, which is far longer than a write takes (a choice of this project). If no result has come by then, or if the session is gone and left no result, `flash-gate` ends the attempt. For that, `flash-unit cancel` stores a mark on the Raspberry Pi 2, waits up to 5 s for the lock, and stores a refusal if the attempt has not begun to write.

`flash-unit` looks for that mark after it has taken the lock and again right before `--yes`, so a start that arrives late writes nothing. Only an answer that starts with `refused: ` says that nothing was written and nothing will be. If the attempt may have begun, or if nobody answers, the message starts with `unknown: ` and the exit status is 3.

### 8.2. Steps

`flash-unit` holds a lock, so that only one session uses the unit, and it refuses if the write marker exists. M-Flasher inherits the lock, so the lock holds while M-Flasher runs, even if the script dies. Its steps are:

1. Check the terminal, `tmux`, and the hashes of the package, of M-Flasher, and of both backups. Switch the 5 V of the USB ports off with `uhubctl`, check that it is off, and wait 15 s. The count of undervoltage events starts at the last line that the kernel log holds at the end of the wait. From then on, any undervoltage event in the kernel log refuses, and so does any of bits 0 to 3 that is set in the value from `vcgencmd get_throttled`. A log that no longer reaches back to that line refuses too.
2. Check the battery count or the owner's answer. If the unit is already in download mode, the last stored count applies, and the script waits until M-Flasher lists the unit (Section 5) and then reads and stores the records (Section 10). If they cannot be read, it says so and goes on. If the unit is not in download mode, `vave-unit` asks for the count. In both modes, the script then ends the `tmux` session `vave-keep-alive`, and it takes the lock of the keep-alive program or refuses, so that no message for the old build reaches the new one. Only then does `vave-unit` send the `7D` message. The unit has 20 s to appear on USB in download mode (a choice of this project).
3. Wait until M-Flasher lists the unit (Section 5), in addition to the 20 s. Then count the units in download mode.
4. Run `m-flasher firmware PACKAGE` without `--yes`, with standard input from `/dev/null` and the output in a file. M-Flasher prints its plan, reads no `yes`, and writes nothing [MF-CLI].
5. Check the output. The plan itself does not name the flash chip. The chip is in the earlier lines `Flash chip ...` and `flash`, and M-Bootloader is in the line `bootloader`, and all three must equal the attested values. The title names the identity of the requested build, its range is the one from the development computer, every listed sector lies in it, and it lists no resource. The script holds a list of the lines that M-Flasher 0.13.0 prints before the plan and in it, and any other line refuses, also in the error output. The only accepted warning says that the installed firmware keeps its data in other places, which can appear over V15.
6. Check the hashes, the 5 V, the undervoltage conditions of step 1, and the number of units again, this time without the wait. Look for the mark of Section 8.1, and create the write marker with the SHA-256 of the package.
7. Run the same command with `--yes` on the terminal of `tmux`. `tmux pipe-pane` copies the text to a file, so the output of M-Flasher itself is neither piped nor redirected. If the last line has not reached the file after 5 s, the write counts as not verified, and the message says so.

### 8.3. Success and Failure

The write has succeeded when M-Flasher exits with status 0 and a line of its text starts with `Done: everything written` or `Nothing to write:`. Status 0 alone is not enough, because M-Flasher also exits with 0 after `Nothing written.`, when its question was declined. With `--yes`, it exits with 0 only after it has verified every range [MF-OPS].

After a successful write the script removes the marker, runs `m-flasher restart`, and stores the result.

After every write, whether it succeeded or not, the script waits 3 s and reads the kernel log again. The wait is needed because the driver looks at the supply only every 2 s [RPI-HWMON]. If the write failed, an undervoltage event goes into the write marker. A log that cannot be read, or that does not reach back to the start of the write, counts as an event. If the write was verified, the event is only a warning.

The script leaves the 5 V off and says so. `just unit-power on` switches it on again. That recipe refuses while the marker exists or another session holds the lock.

The exit status of `restart` does not show that the build runs. M-Flasher recognizes a unit by names such as `FM-1` [MF-MIDI], and this firmware is called `vave-breaker`. `m-flasher info` therefore prints `firmware unknown` for it, which is no failure, and `m-flasher restart` waits 60 s and then exits with 0 [MF-CLI].

`vave-unit wait` runs beside `m-flasher restart` and decides. If the unit answers the status request, it has returned. If it is in download mode, the build has failed, unless REC was held at the restart. The script then waits until M-Flasher lists the unit (Section 5) and reads the records. If neither happens within 60 s, the script stops and says that the owner has to be told.

`just unit-restart` does the same without a write, for a unit in download mode. It switches the 5 V off, waits until M-Flasher lists the unit (Section 5), prints the records before the restart, and refuses while the marker exists. If the unit runs a build of this project, it changes nothing and says `The unit is already running`. If other firmware such as V15 starts, the recipe fails once a write has begun from the Raspberry Pi 2, because a build of this project is then expected. Before the first write it succeeds and names the other firmware.

Two cases of `unit-restart` are open:

- After a write, a restore of V15 makes the recipe fail although V15 is then expected.
- While V15 runs, the recipe refuses with `found 0 units in download mode, expected 1` and does not say that the unit already runs.

In normal mode, keep-alive messages then start in the `tmux` session `vave-keep-alive`. The script waits up to 15 s for the first answer and prints the error if none comes. In bootstrap mode none is sent, because a test build clears the failed-boot counter only after a keep-alive exchange. The first proof then has to start before the keep-alive timer ends, after 300 s.

After any other end of the write, the marker stays, and the script prints the steps of Section 5.3 of `docs/design/device-access.md`. It also does so if a signal ends it during the write. It neither restarts the unit nor tries again.

While the marker exists, every recipe that would write another package or restart the unit refuses. These include `unit test`, `unit download-mode`, `unit-restart`, and `unit-prove`. A marker that cannot be read counts as a marker.

`just flash-repeat` is the one repetition that Section 5.3 allows, and someone has to start it on purpose. It accepts only the package that the marker names, and leaves out the battery check of step 2, because nothing can read the battery in download mode. It still ends the keep-alive session and takes the lock of the keep-alive program. It reads the settings and the attestation again and needs the same permission as the first attempt: the two hashes and the features for a test build, and the questions of Section 7.1 for an audible build and in bootstrap mode.

If the marker records undervoltage, `flash-repeat` refuses with `undervoltage during the write`. The marker also holds the start of the count in the kernel log, so an event counts even if the script died before it could record one. After a restart of the Raspberry Pi 2 the old log is gone, and nobody can tell whether the supply held, so the repetition then needs the owner's answers for a test build too.

After a second failure `flash-repeat` refuses, and only the owner removes the marker, whose path the message names, once the unit holds a whole firmware.

## 9. Host Tool

`vave-unit` runs on the Raspberry Pi 2, because the unit is connected there. `just unit COMMAND` copies it there, calls it over `ssh`, and exits with its exit status. The tool uses the raw MIDI device of the kernel through the standard library. The account on the Raspberry Pi 2 is in the groups `audio` and `plugdev` and has access to that device.

The tool shares the messages, the test commands, and the three record formats with the firmware through `vave-recovery`. The emulator runner keeps copies of its own, so an error in the shared definitions does not pass its checks. `SysExReader` of that crate holds only six bytes, so the tool has a reader of its own for the longer answers.

| Command | Effect |
| --- | --- |
| `status` | Sends the status request, and prints and stores the answer with the time |
| `keep-alive` | Sends the keep-alive message every 60 s and prints each answer, until the unit leaves or nobody reads the output |
| `wait` | Waits up to 60 s for an answer to the status request or for download mode |
| `test NAME` | Sends one test command, after the unit has answered the status request |
| `prove NAME` | Triggers one recovery function and checks what the unit does (Section 7.2) |
| `download-mode` | Sends the `7D` message |
| `records FILE` | Decodes the output of the RAM reader |

The tool holds the messages of Section 6.2 of `docs/design/device-access.md` that it needs as constants, and no command takes free bytes. It refuses unless exactly one MIDI device is named `vave-breaker` or has `FM-1` in its name. The name is the USB product name in sysfs. A unit with another name than `vave-breaker` gets only the `7D` message, because Section 6.2 of that document allows the others only for builds of this project.

The tool empties its input before each request, because an old answer can wait there, and it waits 2 s for the answer. The input counts as empty after 200 ms without a byte, or after 1 s if bytes keep coming, and sending may take 1 s. These limits are choices of this project.

`keep-alive` opens the device only while it uses it, because the kernel lets one program at a time read it. Another command that finds the device in use tries again for 5 s.

`keep-alive` prints the time before every message after the first. If its SSH connection has ended, that line cannot be written, and the program ends before it sends anything. A lock on the Raspberry Pi 2 admits one keep-alive program at a time.

If the unit is in download mode when `wait` starts, `wait` runs beside the restart and expects the unit to leave. Only a unit that has come back in download mode, or that is still there after 60 s, counts.

### 9.1. Output

Each line of the output has the form `name = value`, and errors go to the standard error output. A value that the unit did not supply is `unknown`, and `time` is in seconds since 1970, by the clock of the Raspberry Pi 2.

| Command | Lines |
| --- | --- |
| `status` | `time`, `clock` (`switched` or `found-switched`), `clock_mhz`, `battery` (0 to 1,023), `external_power`, `charger_enabled`, `charge_full` (`yes` or `no`), and `uptime_s` |
| `keep-alive` | One block for each message, with an empty line after it: `time`, `answer` (`received`, `none`, `damaged`, `busy`, or `unchanged` if nothing differs from the block before), and after `received` also `reset_cause`, `system_reset_cause`, `boot_count`, `boot_reason`, and `boot_record_written`. The causes and the reason have a second line whose name ends in `_text`. |
| `wait` | `state` (`running` or `download-mode`), and after `running` also the lines of `status` |
| `prove NAME` | `moment = before` and the lines of a keep-alive answer, `sent`, `waiting`, or `action`, the times `answered_after_ms`, `left_after_ms`, or `arrived_after_ms`, and at the end `state = download-mode`, or for `watchdog` `moment = after` and the lines of the new answer |
| `test NAME`, `download-mode` | `sent`, with the name of the test or `download-mode` |
| `records FILE` | `boot_record`, `clock_record`, and `test_record` (`valid` or `unknown`), each followed by its content if it is valid |

`status` replaces the file `vave-breaker/status` below `XDG_STATE_HOME`, or below `~/.local/state` if that variable holds no absolute path. The file has the same lines as the output. A failed request leaves the old file, so a script compares its `time` with the clock.

### 9.2. Exit Status

| Status | Meaning |
| --- | --- |
| 0 | Done. For `wait`, the unit answered. For `records`, the file was decoded, also if no record is valid. |
| 1 | A file, the output, or the computer failed, or the dump does not have 268 bytes |
| 2 | Wrong arguments |
| 3 | No unit found |
| 4 | More than one unit found |
| 5 | No answer in time |
| 6 | An answer with impossible content |
| 7 | The unit disappeared during the command |
| 8 | The unit does not run firmware of this project |
| 9 | Another program uses the unit |
| 10 | The unit is in download mode, for `wait` and `prove` |
| 11 | `prove` did not see what the unit must do. This includes a count that does not return to 0 before the trigger. Every other error of `prove`, except 13, means that it had not triggered the function. |
| 12 | Nobody switched the unit off for `prove rec` |
| 13 | The unit started normally during `prove rec`, so REC was not held |
| 14 | The boot record holds a reason that starts without REC could give too, so `prove rec` did not begin (Section 7.2) |

`keep-alive` ends only with an error, normally with 3 or 7 when the unit leaves.

### 9.3. Build and Charging

`just unit-build` builds a static program for `armv7-unknown-linux-musleabihf` on the development computer. It needs the target from `rustup` and the linker `rust-lld`, which is part of Rust, and no C compiler. The `justfile` pins the Rust release. The recipe installs that release only if it is missing, and `rustup` checks each download against the published SHA-256. The recipe also removes inherited Cargo and Rust settings, which could put the program elsewhere.

The program starts on the Raspberry Pi 2, and `status` exits with 8 there while the unit runs stock V15 (measured by this project on 2026-12-22).

`just unit-power on` switches the 5 V on with `uhubctl` to charge the unit between sessions, and `just unit-power off` switches it off. The battery count at which charging is needed has not been measured.

## 10. Records in Download Mode

The boot record and the clock record stay in RAM (Section 6 of `docs/design/recovery-core.md` and Section 3.6 of `docs/design/clock-and-status.md`). The flash loader of M-Flasher has no opcode that reads RAM: `FD05` reads flash, and unknown opcodes go to the ROM [MBOOT-LOADER]. The ROM has the memory read `FD07` [MBOOT-SPEC], but M-Flasher never sends it with an address. `run-ram --read` sends `FD61`, which the uploaded program has to answer [MF-JL].

The project has a small program of its own for this, `tools/ram-reader/ram-reader.S`, written from the contract in [MBOOT-SPEC]. `just ram-reader-build` writes it to `target/device/ram-reader.bin`. The pinned LLVM assembles it.

The ROM calls the first byte of the program with a pointer to three words: the send function, the receive function, and the place for a handler. The program stores the send function, enters its handler, and returns 0. It puts a `csync` on both sides of the store that enters the handler, as the program of pi32v2-isa does [ISA-RUNNER].

The handler gets the 31-byte command block, with the command from byte 15, and returns 1 if it has answered, or 0 to leave the command to the ROM. This handler answers only `FD61`, only for `0x01C7F000..0x01C7F800`, and in parts of at most 512 bytes. A zero length and a read that is only partly in this range also go to the ROM. A command for more than 2,048 bytes is therefore not answered in part.

Outside its own image the program writes only to the place for the handler and to the stack of the ROM, where it saves 20 bytes. It contains no access to the flash controller or to any other peripheral.

pi32v2-isa has a similar program under MIT-0, and that project read RAM with it on one FM-1 [ISA-RUNNER]. Its code is not copied, because OD-3 (Section 3 of `docs/design/architecture.md`) does not name that licence.

An agent may run the program (proposal, Section 6.1 of `docs/design/device-access.md`), because it only reads and is gone after a restart. This command reads both records and the record of the test commands:

```sh
m-flasher run-ram /tmp/unit/ram-reader.bin --addr 0x01C30000 --read 0x01C7F000:268 -o /tmp/unit/records.bin
```

The address lies above both places of the flash loader. At `0x01C28000`, `m-flasher restart` could overwrite the reader while the ROM still calls its handler [MF-JL]. The script reads the records before any command that starts the flash loader, because no measurement shows that the loader leaves this RAM alone.

A flash write in the same session should work afterwards, because the loader installs its own handler (inferred). The program has run on the unit, and `m-flasher info` and `m-flasher restart` worked after it (Section 4.7 of `docs/research/device-safety.md`).

## 11. Tests Without a Unit

`just flash-gate-self-test` is part of `just check`. It runs the five scripts in a throwaway repository and puts fake programs first in `PATH`, among them `ssh`, `scp`, `tmux`, `m-flasher`, `vave-unit`, `lsusb`, `uhubctl`, `vcgencmd`, and `dmesg`. The scripts that build and check an image are fakes there too. Like Cargo, the fake build takes what an earlier one has left, and one case leaves another build and a change that git does not show. Neither may reach the package. The fake `m-flasher` prints the texts of the real one and logs its arguments. The gate itself has no switch for tests, so no setting turns a check off.

- One good case for each mode has to reach the write, with the expected commands in order.
- For each message of Sections 5 and 6, one bad case has to refuse with that message before `m-flasher` receives `--yes`. The copies of the scripts log the line of each refusal, and the test fails if no case reached one of them.
- A write with a wrong status, a missing success text, or a lost `tmux` session must not lead to `restart` or to a new attempt.
- A start that arrives after the cancellation must not write, and an open outcome must not look like a refusal.
- One case runs the whole session of Section 7.2, from the first attestation to the first unattended write. `unit-prove` must store a proof only with the exit status of `vave-unit` and the reason in the boot record. A failure or an unclear end must block the rest of the session, the attestation, and another write of that recovery core, and a check that could not be made must store nothing. Two starts without REC must store nothing either, and the third must count as a failure. For `rec`, only an unchanged or lost boot record may give a proof. Other programs in the worktree must have no effect, and a changed program of the session must refuse. A check has to go on after its connection has ended, and it must trigger nothing if the failure cannot be stored.
- `flash-attest` has to write the file only after the last `yes`, and to replace one only after another. Without a terminal, inside `tmux`, with two different backups, with a missing proof, with proofs of another build, or with a wrong value it has to refuse.
- `flash-forget-failure` has to delete the failure and every proof of its build, and nothing of another build. Without a terminal, inside `tmux` or `herdr`, with a wrong code, without the `yes`, or during a check it has to change nothing.
- `unit-timing` has to run only a program that passed its checks, and never the command `firmware` of M-Flasher. It has to refuse while the unit holds the build of a bootstrap session, and while a failure of a recovery function is stored. After a hang it has to ask for the power switch, and otherwise the unit has to run its firmware again.
- `flash-confirm` has to refuse with no terminal, inside `tmux`, with piped answers, and with a wrong digit. A pseudo-terminal supplies the good case.

`just check-device-self-test` builds changed copies of the test build with the code of the trial in Section 5.1: in `tone.rs`, after 2,000,000,000 blocks and after 20, and behind a feature that is off in one build and on in the next. Further cases use a macro of a listed file, a macro of `fm1`, a file that a build script wrote, a portable crate, a nightly feature, an outside crate, a build script, and a procedural macro. `check-build-record` has to reject each one, and the two hashes have to stay the same, because the case would otherwise show nothing new. For the first two, `check-flash-code` has to reject the image too. Small programs in assembly show each kind of constant that it finds, and that it accepts the values beside them. `check-crates` runs on a small repository with one crate of each source, and it has to reject every changed, added, and missing file.

`just check-device` packages both builds, checks both packages, runs the tone, silence, recovery, and clock checks on the applications in them, and deletes the packages. The tests of the runner build packages of their own and change one property at a time, such as the end address, the boot area, or a CRC. The self-test of the device checks damages a real package and compares one with another linked file.

Host tests of `vave-unit` use a simulated unit and clock. For `prove`, a second simulated unit takes its decisions from the real `Supervisor` of the recovery core, and each step runs at several times around the moment at which the core clears its count. A person who switches this unit off and on four times without REC must not get a proof, after any of the other steps. The tests cover split, old, wrong, and oversized answers, and a unit that disappears. The runner tests the RAM reader with a send function of its own (Section 5 of `docs/design/device-toolchain.md`).

In a separate trial on 2026-12-23, the code of M-Flasher 0.13.0 installed a package of this project in a simulated flash, over V15 and over an earlier build. It printed the texts that the plan check expects, and it wrote only the listed sectors.

These tests cannot show that the unit itself accepts a package. The first bootstrap session showed it for one of 20 KiB (Section 4.9 of `docs/research/device-safety.md`).

## 12. Open Questions

1. Does the owner accept the questions of Section 7, which do not work inside `tmux`, and 10 minutes as the age limit for a battery count?
2. Does the owner accept that an agent may run the RAM reader (Section 10)?
3. Which message tells one build of this project from another? The answers hold no build identifier, so "the new build" in Section 5.3 of `docs/design/device-access.md` rests on the verified write.
4. Does the ROM need the `csync` around the store of the handler, and what does the chip do on a misaligned word load? The strict mode of `fm1-live` faults on one (Section 4 of `docs/research/rust-toolchain.md`), and the reader avoids it by reading bytes.
5. Does the owner accept the limits and the proofs of Section 7.2, and that an agent runs `unit-prove` during the session?

## 13. Security Considerations

The threat is an accident by an agent, or a faulty build. An agent that acts against the rules is out of scope, because it can run M-Flasher directly, and so is physical access. Packages carry no signature. The SHA-256 finds a mix-up between the two computers and does not stop someone who controls either one. Nobody here has audited `fm1-cli` or M-Flasher. The parser and the plan check limit an error in the first, and only M-Flasher's own verification limits one in the second.

The settings, the attestation, the backups, the stored records, and the output of M-Flasher, which prints the identifier of the unit, stay outside the repository. `flash-gate` prints only its own messages and those of `flash-unit`. The self-test uses invented values. `vave-unit` treats received bytes as untrusted and holds no unsafe code. The remaining risk is a package that passes every check and does not start, which the recovery core and M-Bootloader are expected to cover.

## 14. Operational Considerations

`vave-unit` has no Cargo features and runs on Linux, on x86-64 and on 32-bit ARM. Each attempt leaves a directory below `host_directory`, and each write leaves a backup of 1 MiB in `host_backup_directory`. The owner decides when to delete old ones.

A write leaves the 5 V off, so the unit does not charge until someone switches it on again. A restart of the Raspberry Pi 2 also switches it on, and the next run of `flash-unit` switches it off.

## 15. References

All sources were read as code or documentation on 2026-12-22, unless an entry says otherwise.

- [CLI-FWSC], [CLI-HUB], [CLI-RUN] fm1-rust at d498a7d, `fm1-cli/src/package/fwsc.rs`, `fm1-cli/src/package/hub.rs`, and `fm1-cli/src/package.rs`, <https://github.com/fm1-rust/fm1-rust>.
- [EMU-FWSC] fm1-emu at c782d1e, `crates/fm1-soc/src/fwsc.rs`, <https://github.com/joakimeriksson/fm1-emu>.
- [ISA-RUNNER] pi32v2-isa, `tools/hwtest/runner.S` and `hw/fm1-2026-10-24-app/README.md`, <https://github.com/jvitkauskas/pi32v2-isa>.
- [MBOOT-LOADER], [MBOOT-SPEC] M-Bootloader, `rust/src/loader.rs`, and `docs/SPEC.md`, Section 10, <https://github.com/jvitkauskas/m-bootloader>.
- [MF-CLI], [MF-JL], [MF-MIDI], [MF-OPS] M-Flasher 0.13.0 with the 32-bit fixes, `src/cli.rs`, `src/jl.rs`, `src/midi.rs`, and `src/ops.rs`, <https://github.com/g-whiz/m-flasher>.
- [RPI-HWMON] Linux 6.12, `drivers/hwmon/raspberrypi-hwmon.c`, read on 2026-12-23, <https://github.com/torvalds/linux/blob/v6.12/drivers/hwmon/raspberrypi-hwmon.c>.
