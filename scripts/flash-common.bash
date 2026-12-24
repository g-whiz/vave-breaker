# shellcheck shell=bash disable=SC2004,SC2034,SC2154
# What flash-gate, flash-confirm, flash-attest, and flash-forget-failure share.
# Source it after set -euo pipefail and after device-toolchain.bash.

# Git exports GIT_DIR and more to a hook in a linked worktree, and they would
# redirect git -C to the wrong worktree.
mapfile -t repository_variables < <(git rev-parse --local-env-vars)
unset "${repository_variables[@]}"

refuse() {
    printf 'refused: %s\n' "$*" >&2
    exit 1
}

permission_text="unattended flashing of test builds with these hashes"
features_form='[a-z0-9_-]+(,[a-z0-9_-]+)*'
settings_names=(host host_directory host_backup_1 host_backup_2 host_backup_directory
    host_m_flasher m_flasher_sha256 uhubctl_location uhubctl_port attestation)
first_part=(backup_1_sha256 backup_2_sha256 flash_chip m_bootloader_version rec_at_power_on)
second_part=(core_hash dependency_hash features watchdog failed_boot_counter usb_recovery_command
    keep_alive_timer rec_button permission)

# Reads the lines "name = value" of the file $1 into the associative array $4.
# $2 is what messages call the file, and $3 what they call a name in it. The
# other arguments are the names that may occur.
read_fields() {
    local file="$1" title="$2" kind="$3" line name number=0
    local -n fields="$4"
    local known=" ${*:5} "
    fields=()
    [[ -f "${file}" && -r "${file}" ]] || refuse "${title} cannot be read"
    while IFS= read -r line || [[ -n "${line}" ]]; do
        number=$((number + 1))
        [[ "${line}" =~ ^([a-z0-9_]+)\ =(\ (.*))?$ ]] \
            || refuse "line ${number} of ${title} does not have the form name = value"
        name="${BASH_REMATCH[1]}"
        [[ "${known}" == *" ${name} "* ]] || refuse "${kind} ${name} is unknown"
        [[ -z "${fields[${name}]+set}" ]] || refuse "${kind} ${name} is repeated"
        [[ -n "${BASH_REMATCH[3]:-}" ]] || refuse "${kind} ${name} is empty"
        fields[${name}]="${BASH_REMATCH[3]}"
    done <"${file}"
}

# Fills the array settings. A value becomes part of a command for ssh, so its
# characters are limited to ones that no shell interprets.
read_settings() {
    local name value form
    local file="${XDG_CONFIG_HOME:-${HOME}/.config}/vave-breaker/device.conf"
    declare -gA settings
    [[ -e "${file}" ]] \
        || refuse "the settings file ${file} is missing. It holds lines of the form name = value for ${settings_names[*]}"
    read_fields "${file}" \
        "the settings file" "the setting" settings "${settings_names[@]}"
    for name in "${settings_names[@]}"; do
        [[ -n "${settings[${name}]:-}" ]] || refuse "the setting ${name} is missing"
        value="${settings[${name}]}"
        [[ "${value}" =~ ^[A-Za-z0-9._/@-]+$ ]] \
            || refuse "the setting ${name} holds a character other than letters, digits, and . _ / @ -"
        case "${name}" in
            host) form='^[A-Za-z0-9_][A-Za-z0-9._@-]*$' ;;
            m_flasher_sha256) form='^[0-9a-f]{64}$' ;;
            uhubctl_location) form='^[0-9]+(-[0-9]+(\.[0-9]+)*)?$' ;;
            uhubctl_port) form='^[0-9]+$' ;;
            *) form='^/' ;;
        esac
        [[ "${value}" =~ ${form} ]] || refuse "the setting ${name} has the wrong form"
    done
    value="$(realpath --canonicalize-missing -- "${settings[attestation]}")"
    [[ "${value}/" != "$(dirname "${common_dir}")"/* && "${value}/" != "${root}"/* ]] \
        || refuse "the attestation is inside the repository"
}

# Fills the array attested from the file $1. Without the second part, the array
# holds only the first.
read_attestation() {
    local name value form names=("${first_part[@]}")
    declare -gA attested
    read_fields "$1" "the attestation" "the attested value" attested "${first_part[@]}" "${second_part[@]}"
    [[ -n "${attested[m_bootloader_version]:-}" && -n "${attested[rec_at_power_on]:-}" ]] \
        || refuse "the attestation names no M-Bootloader test"
    if has_second_part; then
        names+=("${second_part[@]}")
    fi
    for name in "${names[@]}"; do
        value="${attested[${name}]:-}"
        if [[ -z "${value}" ]]; then
            case "${name}" in
                rec_button) refuse "no date for the REC trigger" ;;
                watchdog | failed_boot_counter | usb_recovery_command | keep_alive_timer) refuse "no date for ${name}" ;;
                *) refuse "the attested value ${name} is missing" ;;
            esac
        fi
        case "${name}" in
            *_sha256 | *_hash) form='^[0-9a-f]{64}$' ;;
            flash_chip) form='^0x[0-9A-F]{6}( \((old|new)\))?$' ;;
            m_bootloader_version) form='^m-bootloader [0-9A-Za-z.+_-]+ \(fm1\)$' ;;
            features) form="^${features_form}\$" ;;
            permission) form="^${permission_text}\$" ;;
            *) form='^20[0-9]{2}-[0-9]{2}-[0-9]{2}$' ;;
        esac
        [[ "${value}" =~ ${form} ]] || refuse "the attested value ${name} has the wrong form"
        if [[ "${value}" =~ ^20[0-9]{2}- ]]; then
            [[ "$(date --date="${value}" +%F 2>/dev/null)" == "${value}" ]] \
                || refuse "the attested value ${name} has the wrong form"
            [[ ! "${value}" > "$(date +%F)" ]] || refuse "the attested date ${name} is in the future"
        fi
    done
    [[ "${attested[backup_1_sha256]}" == "${attested[backup_2_sha256]}" ]] \
        || refuse "the two attested backups differ"
}

has_second_part() {
    local name
    for name in "${second_part[@]}"; do
        [[ -z "${attested[${name}]:-}" ]] || return 0
    done
    return 1
}

check_worktree() {
    local changes
    changes="$(git -C "${root}" -c status.showUntrackedFiles=normal status --porcelain)" \
        || refuse "git cannot read the worktree"
    [[ -z "${changes}" ]] || refuse "the worktree has changes"
}

# Puts the files of the current commit into the new directory $1. A build there does not
# depend on a change that git status does not show, or on what an earlier build has left
# in target, which Cargo judges by the times of the files. Sets commit, and lets scripts
# point to the scripts of the commit.
export_commit() {
    check_worktree
    commit="$(git -C "${root}" rev-parse HEAD)"
    mkdir -- "$1"
    git -C "${root}" archive "${commit}" | tar -x -C "$1" || refuse "the commit cannot be exported"
    # The scripts ask git for the main checkout, which holds the toolchain.
    printf 'gitdir: %s\n' "$(git -C "${root}" rev-parse --absolute-git-dir)" >"$1/.git"
    scripts="$1/scripts"
}

# Sets core_hash and dependency_hash to those of the recovery core that the last
# build linked.
read_recovery_hashes() {
    local output form
    form=$'^core hash +([0-9a-f]{64})\ndependency hash +([0-9a-f]{64})$'
    output="$("${scripts}/recovery-hashes")" || refuse "the recovery hashes cannot be computed"
    [[ "${output}" =~ ${form} ]] || refuse "the recovery hashes cannot be computed"
    core_hash="${BASH_REMATCH[1]}"
    dependency_hash="${BASH_REMATCH[2]}"
}

ssh_options=(-o BatchMode=yes -o ConnectTimeout=10 -o ServerAliveInterval=5 -o ServerAliveCountMax=3)

# Runs a command on the recovery computer. ssh joins the arguments with spaces and
# a shell there splits them again, so they hold only the characters of a setting.
remote() {
    ssh "${ssh_options[@]}" -- "${settings[host]}" "$*" </dev/null
}

# Runs a command of flash-unit there before the script is copied.
remote_unit() {
    ssh "${ssh_options[@]}" -- "${settings[host]}" "bash -s -- $*" <"${flash_unit:-${scripts}/flash-unit}"
}

# Opens the terminal of the owner on descriptor 3. Standard input is never read,
# so a pipe cannot answer. Other processes can type into tmux, screen, and herdr.
open_terminal() {
    [[ -z "${TMUX:-}${STY:-}${HERDR_ENV:-}" && "${TERM:-}" != tmux* && "${TERM:-}" != screen* ]] \
        || refuse "the owner cannot answer inside tmux, screen, or herdr, so use a plain terminal window"
    { exec 3<>/dev/tty; } 2>/dev/null || refuse "there is no terminal at which the owner can answer"
}

# Shows the question $1 and reads the answer into the variable answer. What was
# typed before the question appeared is discarded.
ask() {
    python3 -I -c 'import termios; termios.tcflush(3, termios.TCIFLUSH)' \
        || refuse "the terminal cannot discard earlier input"
    printf '%s ' "$1" >&3
    IFS= read -r -u 3 answer || refuse "the terminal closed before an answer"
}

ask_yes() {
    ask "$1 Type yes:"
    [[ "${answer}" == yes ]] || refuse "the owner did not confirm"
}
