set positional-arguments
set shell := ["bash", "-euo", "pipefail", "-c"]

# CI is set by GitHub Actions. There, ${CI:+--locked} makes a stale Cargo.lock an error instead of resolving again.

# List the available recipes
default:
    @just --list --unsorted

# Run every check: prose, shell, the self-tests of the checkers, spelling, TOML formatting, workflows, references to project documents, the tables of the interface, the Rust checks that no target affects, and the Rust checks on the host
[group('checks')]
check: check-prose check-shell check-commit-message-self-test check-prose-self-test check-rust-comments-self-test check-doc-headings-self-test check-doctest-attributes-self-test check-feature-docs-self-test check-workflow-pins-self-test check-doc-references-self-test check-lint-tables-self-test merge-branch-self-test publish-page-self-test flash-gate-self-test check-typos check-toml check-workflows check-workflow-pins check-doc-references check-breaks check-breaks-self-test check-interface-shapes check-rust check-host

# Check the prose of Markdown files and of Rust documentation comments in the given files, or in every Markdown and Rust file when none are given
[group('checks')]
[no-cd]
[no-exit-message]
check-prose *paths:
    @python3 -I "{{ justfile_directory() }}/scripts/check-prose" "$@"

# Check that the prose checker reports exactly the expected findings on its fixtures
[group('checks')]
check-prose-self-test:
    @python3 -I scripts/self-test-checker check-prose

# Run shellcheck on every shell script and on the shell inside every recipe
[group('checks')]
check-shell:
    @scripts/check-shell

# Check a commit message file for attribution, non-ASCII text, and subject format
[group('checks')]
[no-cd]
[no-exit-message]
check-commit-message *file:
    @python3 -I "{{ justfile_directory() }}/scripts/check-commit-message" "$@"

# Check that the commit message checker accepts a clean message, rejects attribution, and strips it
[group('checks')]
check-commit-message-self-test:
    #!/usr/bin/env bash
    set -euo pipefail
    work="$(mktemp -d)"
    trap 'rm -rf -- "${work}"' EXIT
    printf 'Add the parameter ramp\n\nThe body says why.\n' >"${work}/good"
    printf 'Add the parameter ramp\n\nCo-Authored-By: Someone <someone@example.com>\n' >"${work}/bad"
    printf 'Add the parameter ramp\n\nThe body says why.\nGenerated  with Claude\nClaude Code: generated with care\n' >"${work}/generated"
    python3 -I scripts/check-commit-message "${work}/good"
    if python3 -I scripts/check-commit-message "${work}/bad" >/dev/null; then
        printf 'check-commit-message accepted an attribution line\n' >&2
        exit 1
    fi
    python3 -I scripts/check-commit-message --strip-attribution "${work}/generated" >"${work}/stripped"
    if ! cmp "${work}/good" "${work}/stripped"; then
        printf 'check-commit-message --strip-attribution did not remove exactly the attribution lines\n' >&2
        exit 1
    fi
    printf 'check-commit-message self-test passed\n'

# Check that Rust source holds only API documentation and safety comments, and ordinary line comments only in the crates that scripts/rust-comment-exceptions.txt lists, in the given files or in every Rust file when none are given
[group('checks')]
[no-cd]
[no-exit-message]
check-rust-comments *paths:
    @python3 -I "{{ justfile_directory() }}/scripts/check-rust-comments" "$@"

# Check that the Rust comment checker reports exactly the expected findings on its fixtures
[group('checks')]
check-rust-comments-self-test:
    @python3 -I scripts/self-test-checker check-rust-comments

# Check the names and order of the headings in item documentation, in the given files or in every Rust file when none are given
[group('checks')]
[no-cd]
[no-exit-message]
check-doc-headings *paths:
    @python3 -I "{{ justfile_directory() }}/scripts/check-doc-headings" "$@"

# Check that the heading checker reports exactly the expected findings on its fixtures
[group('checks')]
check-doc-headings-self-test:
    @python3 -I scripts/self-test-checker check-doc-headings

# Check that no documentation code block is marked ignore, in the given files or in every Rust file and README.md when none are given
[group('checks')]
[no-cd]
[no-exit-message]
check-doctest-attributes *paths:
    @python3 -I "{{ justfile_directory() }}/scripts/check-doctest-attributes" "$@"

# Check that the doctest attribute checker reports exactly the expected findings on its fixtures
[group('checks')]
check-doctest-attributes-self-test:
    @python3 -I scripts/self-test-checker check-doctest-attributes

# Check that crate-level documentation names every Cargo feature, for the given manifests or for the workspace when none are given
[group('checks')]
[no-cd]
[no-exit-message]
check-feature-docs *manifests:
    @python3 -I "{{ justfile_directory() }}/scripts/check-feature-docs" "$@"

# Check that the feature documentation checker reports exactly the expected findings on its fixtures
[group('checks')]
check-feature-docs-self-test:
    @python3 -I scripts/self-test-checker check-feature-docs

# Check that every Cargo workspace but the root one holds an exact copy of the lint tables of the root one, because Cargo shares them only within a workspace
[group('checks')]
[no-cd]
[no-exit-message]
check-lint-tables:
    @python3 -I "{{ justfile_directory() }}/scripts/check-lint-tables"

# Check that the lint table checker reports exactly the expected findings on its fixtures
[group('checks')]
check-lint-tables-self-test:
    @python3 -I scripts/self-test-checker check-lint-tables

# Check every GitHub Actions workflow with actionlint
[group('checks')]
check-workflows:
    actionlint

# Check that every workflow and composite action pins each action to a full commit SHA, and that every workflow grants read access only and avoids pull_request_target, in the given files or in every one when none are given
[group('checks')]
[no-cd]
[no-exit-message]
check-workflow-pins *paths:
    @python3 -I "{{ justfile_directory() }}/scripts/check-workflow-pins" "$@"

# Check that the workflow pin checker reports exactly the expected findings on its fixtures
[group('checks')]
check-workflow-pins-self-test:
    @python3 -I scripts/self-test-checker check-workflow-pins

# Check that code and configuration cite no project document, section, or rule identifier, in the given files or in every Rust, TOML, YAML, and JSON file, the justfile, and every file under scripts/ except the cases of this checker when none are given
[group('checks')]
[no-cd]
[no-exit-message]
check-doc-references *paths:
    @python3 -I "{{ justfile_directory() }}/scripts/check-doc-references" "$@"

# Check that the document reference checker reports exactly the expected findings on its fixtures
[group('checks')]
check-doc-references-self-test:
    @python3 -I scripts/self-test-checker check-doc-references

# Install the pre-commit, commit-msg, and post-merge git hooks
[group('checks')]
hooks-install:
    pre-commit install

# Squash-merge BRANCH onto main from the main checkout, push main, then remove its worktree and branch
[group('git')]
merge BRANCH *ARGS:
    @scripts/merge-branch "$@"

# Remove the worktrees and branches that are already squash-merged into main
[group('git')]
worktree-prune:
    @scripts/worktree-prune

# Check in throwaway repositories that merge and worktree-prune lose no work and report the state they leave
[group('git')]
merge-branch-self-test:
    @scripts/self-test-merge-branch

# Format the Rust code of the workspace, every Rust file that git tracks or does not ignore, which includes the files that a crate pulls in with include!, and every TOML file
[group('rust')]
fmt:
    #!/usr/bin/env bash
    set -euo pipefail
    listing="$(mktemp)"
    trap 'rm -f "${listing}"' EXIT
    if ! git ls-files -z --cached --others --exclude-standard -- '*.rs' >"${listing}"; then
        printf '%s\n' "fmt: git ls-files failed, so the Rust files that a crate pulls in with include! cannot be listed." >&2
        exit 1
    fi
    files=()
    while IFS= read -r -d '' file; do
        if [[ -f "${file}" ]]; then
            files+=("${file}")
        fi
    done <"${listing}"
    if [[ "${#files[@]}" -eq 0 ]]; then
        printf '%s\n' "fmt: git ls-files listed no Rust file, so the Rust files that a crate pulls in with include! cannot be listed." >&2
        exit 1
    fi
    cargo fmt --all -- "${files[@]}"
    taplo fmt

# Run the Rust checks that no target affects: comments, headings, doctest attributes, feature documentation, lint tables, formatting, and unused and denied dependencies
[group('checks')]
check-rust: check-rust-comments check-doc-headings check-doctest-attributes check-feature-docs check-lint-tables check-fmt check-unused-deps check-deny

# Run the Rust checks that compile for the host: Clippy, documentation, doctests, and tests
[group('host')]
check-host: check-host-clippy check-host-doc check-host-doctest test-host

# Check that the Rust code of the workspace and every Rust file that git tracks or does not ignore, which includes the files that a crate pulls in with include!, is formatted
[group('checks')]
check-fmt:
    #!/usr/bin/env bash
    set -euo pipefail
    listing="$(mktemp)"
    trap 'rm -f "${listing}"' EXIT
    if ! git ls-files -z --cached --others --exclude-standard -- '*.rs' >"${listing}"; then
        printf '%s\n' "check-fmt: git ls-files failed, so the Rust files that a crate pulls in with include! cannot be listed." >&2
        exit 1
    fi
    files=()
    while IFS= read -r -d '' file; do
        if [[ -f "${file}" ]]; then
            files+=("${file}")
        fi
    done <"${listing}"
    if [[ "${#files[@]}" -eq 0 ]]; then
        printf '%s\n' "check-fmt: git ls-files listed no Rust file, so the Rust files that a crate pulls in with include! cannot be listed." >&2
        exit 1
    fi
    cargo fmt --all --check -- "${files[@]}"

# Run Clippy for the host on every target and feature of the workspace, failing on any warning
[group('host')]
check-host-clippy:
    CARGO_BUILD_WARNINGS=deny cargo clippy ${CI:+--locked} --workspace --all-targets --all-features

# Build the API documentation of the workspace for the host, failing on any rustdoc warning
[group('host')]
check-host-doc:
    CARGO_BUILD_WARNINGS=deny cargo doc ${CI:+--locked} --workspace --no-deps --all-features

# Run the doctests of the workspace on the host
[group('host')]
check-host-doctest:
    CARGO_BUILD_WARNINGS=deny cargo test ${CI:+--locked} --doc --workspace --all-features

# Run the tests of the workspace on the host
[group('host')]
test-host:
    CARGO_BUILD_WARNINGS=deny cargo nextest run ${CI:+--locked} --workspace --all-features --profile default --no-tests=fail

# Run the long tests of the sound engine, the sequencer, and the projects on the host, with optimization and overflow checks, run by CI only
[group('host')]
test-host-long:
    CARGO_BUILD_WARNINGS=deny CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true cargo nextest run ${CI:+--locked} --release --package vave-engine --package vave-seq --package vave-project --run-ignored only --no-tests=fail -E 'not test(/::large_/)'

# Search the states of the project store with 3 and 4 projects, which takes hours, after a change to the store
[group('host')]
test-host-store-search:
    CARGO_BUILD_WARNINGS=deny CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true cargo nextest run --release --package vave-project --run-ignored only --no-tests=fail --no-capture -E 'test(/::large_/)'

# Check licences, security advisories, duplicate crates, and crate sources with cargo-deny, which needs network access
[group('checks')]
check-deny:
    cargo deny ${CI:+--locked} check

# Check every file of the repository for spelling mistakes
[group('checks')]
check-typos:
    typos

# Check that every TOML file is formatted
[group('checks')]
check-toml:
    taplo fmt --check

# Check the workspace for unused dependencies
[group('checks')]
check-unused-deps:
    cargo machete

# Check that every combination of Cargo features compiles for the host, run by CI only
[group('host')]
check-host-features:
    CARGO_BUILD_WARNINGS=deny cargo hack check ${CI:+--locked} --workspace --all-targets --feature-powerset

# Check that the workspace builds for the host with the toolchain of its declared rust-version, run by CI only
[group('host')]
check-host-msrv:
    CARGO_BUILD_WARNINGS=deny cargo hack check ${CI:+--locked} --workspace --all-targets --rust-version

# Turn a part of a WAV file into compressed samples, by default of 3 bits at 22,050 Hz. The breaks of the firmware need --shaping 0.5. ARGUMENTS are the options, the WAV file, and the file to write, with paths from the current directory. --help prints the options
[group('host')]
[no-cd]
samples *ARGUMENTS:
    @cargo run --quiet ${CI:+--locked} --release --manifest-path "{{ justfile_directory() }}/Cargo.toml" --package vave-samples -- "$@"

# Write a coverage report of the host tests to target/lcov.info, run by CI only
[group('host')]
coverage:
    cargo llvm-cov nextest ${CI:+--locked} --workspace --all-features --profile default --no-tests=fail --lcov --output-path target/lcov.info

# Install the pinned device toolchain into .toolchain/ of the main checkout, which every worktree shares, after checking each archive against its pinned SHA-256
[group('device')]
toolchain-install:
    @scripts/toolchain-install

# Build one device image for the emulator into target/device: vave-firmware, vave-firmware-test, vave-firmware-emulator, or vave-dsp-check
[group('device')]
device-build IMAGE:
    @scripts/device-build "$@"

# Run every device check in the emulator, which needs the toolchain that toolchain-install installs
[group('device')]
check-device: check-emulator-runner test-emulator-runner check-device-tone check-device-silence check-device-dsp check-device-cost-table check-device-recovery check-device-recovery-block check-device-clock-code check-device-stack-depth check-device-frame-sizes check-device-flash-code check-device-build-record check-device-package check-device-prototype check-device-ram-reader check-device-ram-reader-self-test check-device-ram-timing check-device-ram-timing-self-test check-device-self-test device-size

# Check that the firmware plays a sine of 1,000 Hz at -40 dBFS on both channels, that its emulator build also logs, and that its default build holds no address of the log register
[group('device')]
check-device-tone: (device-build "vave-firmware") (device-build "vave-firmware-emulator")
    @scripts/emulator-runner run -- tone target/device/vave-firmware.bin
    @scripts/emulator-runner run -- tone-with-log target/device/vave-firmware-emulator.bin

# Check that the kernels give the same results in the emulator as on the host, bit for bit, and that no portable code in them multiplies or divides 64-bit numbers
[group('device')]
check-device-dsp: (device-build "vave-dsp-check")
    @scripts/emulator-runner run -- results target/device/vave-dsp-check.bin
    @scripts/check-wide-math target/device/vave-dsp-check.elf

# Check that the costs with which the engine plans a block match the estimates of device-cost
[group('device')]
check-device-cost-table: (device-build "vave-dsp-check")
    @scripts/emulator-runner run -- cost-table target/device/vave-dsp-check.bin

# Check that the audio output of the test build is silent, that it writes no log, and that it holds no address of the log register
[group('device')]
check-device-silence: (device-build "vave-firmware-test")
    @scripts/emulator-runner run -- silence target/device/vave-firmware-test.bin

# Check in the emulator that the recovery core resets a build that hangs, asks for download mode when it must, and leaves a running build alone, that the clock switch works or refuses, and that the firmware answers status requests
[group('device')]
check-device-recovery: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/emulator-runner run -- recovery target/device/vave-firmware.bin target/device/vave-firmware-test.bin

# Check that the release build and the test build hold the same recovery core with the parameters of their kind, and that both check for a clock of 320 MHz, then print the core hash and the dependency hash
[group('device')]
check-device-recovery-block: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/emulator-runner run -- recovery-block target/device/vave-firmware.bin target/device/vave-firmware-test.bin target/device/vave-recovery-core.bin
    @scripts/recovery-hashes

# Check that the clock switch of each firmware image is in RAM and stays there, and that its timing loops are aligned and hold only the additions that the firmware counts
[group('device')]
check-device-clock-code: (device-build "vave-firmware") (device-build "vave-firmware-test") (device-build "vave-firmware-emulator")
    @scripts/check-clock-code target/device/vave-firmware.elf target/device/vave-firmware-test.elf target/device/vave-firmware-emulator.elf

# Check that no path through the release build or the test build can use up the main stack or the stack of the interrupts
[group('device')]
check-device-stack-depth: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/check-stack-depth target/device/vave-firmware.elf target/device/vave-firmware-test.elf

# Check that no function of the sound engine has a stack frame above 2 KiB in the image with the kernels
[group('device')]
check-device-frame-sizes: (device-build "vave-dsp-check")
    @scripts/check-frame-sizes target/device/vave-dsp-check.elf

# Check that no firmware image, and not the larger image of the interface, holds the storage routine of the board support crate or a direct constant that reaches the registers of the flash
[group('device')]
check-device-flash-code: (device-build "vave-firmware") (device-build "vave-firmware-test") (device-build "vave-firmware-emulator") (device-build "vave-prototype")
    @scripts/check-flash-code target/device/vave-firmware.elf target/device/vave-firmware-test.elf target/device/vave-firmware-emulator.elf target/device/vave-prototype.elf

# Check that the recovery hashes cover the unsafe code and the outside crates of the release build and the test build, and that the files of these crates are the pinned ones, and print the features of both
[group('device')]
check-device-build-record: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/check-build-record target/device/vave-firmware.record target/device/vave-firmware.bin
    @scripts/check-build-record target/device/vave-firmware-test.record target/device/vave-firmware-test.bin
    @scripts/check-crates target/device/vave-firmware.record target/device/vave-firmware-test.record

# Assemble the program that reads RAM in download mode into target/device/ram-reader.bin
[group('device')]
ram-reader-build:
    @scripts/ram-reader-build

# Check that the program that reads RAM in download mode is small, stores only where it may, and holds no peripheral address, and that it answers only reads of 0x01C7F000..0x01C7F800 when it is called as the ROM calls it
[group('device')]
check-device-ram-reader: ram-reader-build
    @scripts/check-ram-reader target/device/ram-reader.bin
    @scripts/emulator-runner run -- ram-reader target/device/ram-reader.bin

# Check that the checks of the program that reads RAM reject changed programs
[group('device')]
check-device-ram-reader-self-test:
    @scripts/self-test-ram-reader

# Build the program that times instructions and kernels in the RAM of a unit in download mode, with the sound engine at the optimization level s, or at 3 as in the firmware, into target/device/ram-timing-LEVEL.bin
[group('device')]
ram-timing-build LEVEL:
    @scripts/ram-timing-build "$1"

# Check that the timing program of both levels names no register but those of TIMER4 and the cycle counter, that it uses nothing else when it is called as the ROM calls it, that it puts every register back, and that each command ends in time
[group('device')]
check-device-ram-timing: (ram-timing-build "s") (ram-timing-build "3")
    @scripts/check-ram-timing target/device/ram-timing-s target/device/ram-timing-3
    @scripts/emulator-runner run -- ram-timing target/device/ram-timing-s.bin
    @scripts/emulator-runner run -- ram-timing target/device/ram-timing-3.bin

# Print the instructions of the timing program with the optimization level s or 3 that no emulator run executes, so that a review covers them
[group('device')]
ram-timing-unexecuted LEVEL: (ram-timing-build LEVEL)
    @scripts/check-ram-timing --unexecuted "target/device/ram-timing-$1"

# Check that the checks of the timing program reject changed programs
[group('device')]
check-device-ram-timing-self-test: (ram-timing-build "s")
    @scripts/self-test-ram-timing

# Pack vave-firmware or vave-firmware-test for M-Flasher into target/device/package and check the package, without flashing anything
[group('device')]
device-package IMAGE: (device-build IMAGE)
    @scripts/device-package "$1" target/device/package

# Check that the packages of the release build and the test build hold their application and nothing else, and run the checks in the emulator on what they hold
[group('device')]
check-device-package: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/check-device-package

# Check that the image that shows the interface in the emulator starts, answers its keys on the screens, plays its song without a late block of audio, and leaves room on both stacks
[group('device')]
check-device-prototype: (device-build "vave-prototype")
    @scripts/emulator-runner run -- prototype target/device/vave-prototype.bin

# Build the interface for the emulator, and the page of the emulator from its pinned commit, into target/prototype/page. The image and its package are for the emulator only and are never flashed. The first run downloads the emulator and the WebAssembly target of the Rust toolchain
[group('device')]
emulator-page-build: (device-build "vave-prototype")
    @scripts/emulator-page build

# Show the interface in the browser: build the page, and serve it on 127.0.0.1 only, at the given port, until Ctrl+C
[group('device')]
emulator-page PORT="8642": emulator-page-build
    @scripts/emulator-page serve "$1"

# Print what the dependency hash of the recovery core covers, so that two versions can be compared
[group('device')]
recovery-inputs:
    @scripts/recovery-hashes --inputs

# Check that the device checks reject images that they must not accept, and that the dependency hash changes with everything that can alter the recovery functions, and that the check of the build rejects unsafe code that the hashes do not show
[group('device')]
check-device-self-test: (device-build "vave-firmware") (device-build "vave-firmware-test") (device-build "vave-firmware-emulator") (device-build "vave-dsp-check") (device-build "vave-prototype")
    @scripts/self-test-device-checks
    @scripts/self-test-recovery-hashes
    @scripts/self-test-build-record

# Estimate the cycles of the slowest block and of a busy one, with each of their parts and its largest cost in any block, and of a frame of both decoders for samples, from the instructions that the emulator runs
[group('device')]
device-cost: (device-build "vave-dsp-check")
    @scripts/emulator-runner run -- cost target/device/vave-dsp-check.bin

# The Rust release that builds vave-unit for the Raspberry Pi 2 and the page that simulates the interface. Rustup checks each download against the published SHA-256.
pinned_toolchain := "1.100.1"

# Build vave-unit, the program that talks to the unit, as a static binary for the Raspberry Pi 2 into target/armv7-unknown-linux-musleabihf/release/vave-unit. Installs the pinned Rust release for it when that is missing
[group('device')]
unit-build:
    #!/usr/bin/env bash
    set -euo pipefail
    target=armv7-unknown-linux-musleabihf
    # Variables such as CARGO_TARGET_DIR would put the program elsewhere, and the old one would stay here.
    mapfile -t variables < <(compgen -e | grep -E '^(CARGO|RUST)' | grep -vxE 'CARGO_HOME|RUSTUP_HOME|CARGO_BUILD_JOBS' || true)
    unset "${variables[@]}"
    if ! rustup target list --installed --toolchain "{{ pinned_toolchain }}" 2>/dev/null | grep -qx "${target}"; then
        rustup toolchain install "{{ pinned_toolchain }}" --profile minimal --no-self-update --target "${target}"
    fi
    export CARGO_BUILD_WARNINGS=deny CARGO_TARGET_ARMV7_UNKNOWN_LINUX_MUSLEABIHF_LINKER=rust-lld
    cargo "+{{ pinned_toolchain }}" build --locked --release --package vave-unit --target "${target}" --target-dir target

# Draw each screen of the interface on the host into DIRECTORY, one PNG file each
[group('host')]
interface-screens DIRECTORY:
    @cargo run --quiet --locked --package vave-ui --example screens -- "$1"

# Play the demonstration song on the host into DIRECTORY, as a WAV file and a table of what enters when
[group('host')]
music DIRECTORY:
    @cargo run --quiet --locked --release --package vave-project --example music -- "$1"

# Draw the icons and characters of the interface into crates/vave-ui/src/shapes.rs. The first run downloads Pillow, which it draws with, into target/interface-shapes
[group('host')]
interface-shapes:
    @scripts/interface-shapes write

# Check that assets/breaks holds only the files of the breaks, compare the breaks, their table, and their licence note with their checksums, and decode every block
[group('checks')]
check-breaks:
    @scripts/check-breaks-files assets/breaks
    @cargo nextest run ${CI:+--locked} --package vave-samples -E 'test(the_breaks_of_the_firmware)'

# Check with changed copies of assets/breaks that check-breaks rejects any other file and any changed one
[group('checks')]
check-breaks-self-test:
    @scripts/self-test-breaks-files

# Check that crates/vave-ui/src/shapes.rs holds what interface-shapes draws
[group('checks')]
check-interface-shapes:
    @scripts/interface-shapes check

# Build the page that simulates the interface into target/interface-page, and check its files. It holds the interface as WebAssembly and no firmware. Installs the pinned Rust release with its WebAssembly target when that is missing
[group('host')]
interface-page-build:
    @scripts/interface-page build "{{ pinned_toolchain }}"

# Build the page as interface-page-build does, for publishing. It fails when files are changed or untracked, or when the commit is not on origin/main as of the last fetch, because the page links the source of its commit
[group('host')]
interface-page-publishable:
    @scripts/interface-page publishable "{{ pinned_toolchain }}"

# Publish the page that simulates the interface from main on GitHub Pages, where everyone can see it: check the settings of Pages, start its workflow, cancel it if it is for another commit, and wait for the end. A new kind of content on the page needs the owner's approval first
[group('host')]
interface-page-publish:
    @scripts/publish-page

# Check with a stand-in for gh that the page is published only with the right settings and from the right commit
[group('host')]
publish-page-self-test:
    @scripts/self-test-publish-page

# Show the page that simulates the interface: build it, and serve it on 127.0.0.1 only, at the given port, until Ctrl+C
[group('host')]
interface-page PORT="8643": interface-page-build
    @scripts/serve-page target/interface-page "$1"

# Report the size of each device image
[group('device')]
device-size: (device-build "vave-firmware") (device-build "vave-firmware-test") (device-build "vave-firmware-emulator") (device-build "vave-dsp-check") (device-build "vave-prototype")
    @scripts/device-size

# Run Clippy, rustdoc, the feature documentation check, and cargo-deny on the emulator runner, which is a workspace of its own
[group('device')]
check-emulator-runner:
    CARGO_BUILD_WARNINGS=deny scripts/emulator-runner clippy --all-targets
    CARGO_BUILD_WARNINGS=deny scripts/emulator-runner doc --no-deps
    python3 -I scripts/check-feature-docs tools/vave-emulator-runner/Cargo.toml
    scripts/emulator-runner deny

# Run the tests of the emulator runner, which prove that its checks reject a wrong frequency, a wrong level, silence, a corrupted result, and a changed or missing recovery core
[group('device')]
test-emulator-runner:
    CARGO_BUILD_WARNINGS=deny scripts/emulator-runner nextest run --no-tests=fail

# Build, package, and check vave-firmware or vave-firmware-test as before a flash write, without the attestation and without contact to the recovery computer
[group('unit')]
flash-check IMAGE:
    @scripts/flash-gate check "$1"

# Check vave-firmware or vave-firmware-test and write it to the unit, through the recovery computer. A test build needs a complete attestation, and an audible build also needs the owner at a terminal
[group('unit')]
flash IMAGE:
    @scripts/flash-gate flash "$1"

# Check the test build and write it to the unit in a bootstrap session, which needs the owner at a terminal and proves the recovery core that the attestation does not name yet
[group('unit')]
flash-bootstrap:
    @scripts/flash-gate bootstrap

# Write the package of a failed or interrupted write once more, after reading why it failed. Needs the same permission or answers as the first write
[group('unit')]
flash-repeat:
    @scripts/flash-gate repeat

# Write the attestation, which only the owner may do, at a terminal. The recovery core and the dates that it names come from the results of unit-prove
[group('unit')]
flash-attest:
    @scripts/flash-attest

# Clear a stored failure of a recovery function, which only the owner may do, at a terminal. It also deletes every proof of that build, so the bootstrap session starts again
[group('unit')]
flash-forget-failure:
    @scripts/flash-forget-failure

# Switch the 5 V of the USB ports on, to charge the unit, or off. The recipe refuses to switch it on during a write or while one is incomplete
[group('unit')]
unit-power STATE:
    @scripts/flash-gate power "$1"

# Run a command of vave-unit on the recovery computer, which the unit is connected to: status, keep-alive, wait, test NAME, download-mode, or records FILE
[group('unit')]
unit +COMMAND:
    @scripts/flash-gate unit "$@"

# Restart the unit from download mode, print its records first, and wait until it answers. The recipe refuses while a write is incomplete
[group('unit')]
unit-restart: unit-build ram-reader-build
    @scripts/flash-gate restart

# Trigger one recovery function of the build of a bootstrap session, with the programs that flash-bootstrap has copied to the recovery computer, check what the unit did, store the result for flash-attest, and restart the unit. NAME is watchdog, which comes first, failed-starts, usb-recovery, keep-alive, which takes 300 s, or rec, which needs a person at the unit. A function that fails ends the session
[group('unit')]
unit-prove NAME:
    @scripts/flash-gate prove "$1"

# Build and check the timing program with the optimization level s or 3 from a clean commit, run it in the RAM of the unit in download mode, start the firmware of the unit again, and print each measured cost beside the published one and the estimate. It writes no flash. If the unit hangs, a person has to switch it off and on
[group('unit')]
unit-timing LEVEL: unit-build
    @scripts/flash-gate timing "$1"

# Check with fake programs that the flash scripts refuse in every case in which they must, and that no failed check or failed write leads to another write or a restart
[group('unit')]
flash-gate-self-test:
    @scripts/self-test-flash-gate
