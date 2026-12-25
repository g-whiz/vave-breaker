# shellcheck shell=bash
# What the scripts for the device share. Source it after set -euo pipefail.

scripts="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(dirname "${scripts}")"
# shellcheck source=scripts/device-pins.bash
source "${scripts}/device-pins.bash"

say() {
    printf '%s: %s\n' "${0##*/}" "$*" >&2
}

die() {
    say "$@"
    exit 1
}

common_dir="$(git -C "${root}" rev-parse --path-format=absolute --git-common-dir)"
# One copy in the main checkout serves every worktree.
toolchains="$(dirname "${common_dir}")/.toolchain"
key="$(printf '%s\n' "${RUST_SHA256}" "${LLVM_SHA256}" "${CARGO_SHA256}" | sha256sum)"
toolchain="${toolchains}/${key:0:16}"
runner="${root}/tools/vave-emulator-runner"

cargo_home="${toolchains}/cargo"
# Exists once the crates that this toolchain and both lock files need are fetched.
crates="$(cat "${root}/Cargo.lock" "${runner}/Cargo.lock" | sha256sum)"
ready="${cargo_home}/ready-${key:0:16}-${crates:0:16}"

# The packager comes from the repository and the revision that Cargo.lock pins
# for the board support crate.
packager_source="$(sed -n '/^name = "fm1"$/,/^$/s/^source = "git+\(.*\)"$/\1/p' "${root}/Cargo.lock")"
packager_revision="${packager_source##*#}"
packager="${toolchain}/packager-${packager_revision:0:16}"

# Only toolchain-install may download, so everything else runs Cargo offline.
use_toolchain() {
    local settings
    # A profile, another source of crates, or a wrapper there would change every build
    # without a trace in the repository.
    for settings in "${cargo_home}"/config{,.toml}; do
        [[ ! -e "${settings}" && ! -L "${settings}" ]] || die "remove ${settings}, because no build may depend on it"
    done
    [[ -d "${toolchain}" && -e "${ready}" ]] \
        || die "the device toolchain, or a crate that Cargo.lock names, is not installed, run: just toolchain-install"
    export CARGO_HOME="${cargo_home}" CARGO_NET_OFFLINE=true
}

use_packager() {
    use_toolchain
    [[ -d "${packager}" ]] || die "the packager is not installed, run: just toolchain-install"
}
