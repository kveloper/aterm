#!/usr/bin/env bash
# Keep the entry point last so a truncated download cannot start the installer.
set -euo pipefail
# The Linux console may have only an ASCII font before agentlab starts.
export LC_ALL=C LANG=C LANGUAGE=C

install_agentlab() {
    local script=${BASH_SOURCE[0]:-} root
    if (( $# > 1 )) || [[ ${1:-} != "" && $1 != --build-only && $1 != --restore ]]; then
        echo 'Usage: bash install.sh [--build-only | --restore]' >&2
        exit 2
    fi

    # Use a local checkout only when running its script directly.
    if [[ -f $script ]]; then
        root=$(cd -- "$(dirname -- "$script")" && pwd -P)
        if [[ -f $root/scripts/install-debian.sh && -f $root/Cargo.toml ]]; then
            exec bash "$root/scripts/install-debian.sh" "$@"
        fi
    fi
    if [[ ${1:-} == --restore && -f /usr/local/share/agentlab/restore.sh ]]; then
        exec bash /usr/local/share/agentlab/restore.sh
    fi

    # The script may be coming from stdin. Keep prompts and child programs off that pipe.
    if [[ -z ${1:-} && ! -t 0 ]] && ! ( : </dev/tty ) 2>/dev/null; then
        echo "Run this installer in an interactive terminal to confirm the boot change." >&2
        exit 1
    fi
    # Build under HOME because /tmp may be a small tmpfs or mounted noexec.
    work=$(mktemp -d -- "$HOME/.agentlab-install.XXXXXXXX")
    trap 'rm -rf -- "$work"' EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM
    trap 'exit 129' HUP

    echo "Downloading the agentlab source code, font and icons from GitHub..."
    curl -qfsSL --proto '=https' --proto-redir '=https' --retry 3 \
        -o "$work/source.tar.gz" https://codeload.github.com/kveloper/aterm/tar.gz/refs/heads/main
    mkdir "$work/source"
    tar -xzf "$work/source.tar.gz" -C "$work/source" --strip-components=1 --no-same-owner
    root="$work/source"
    for file in Cargo.toml Cargo.lock build.rs native/display.c src/main.rs config.toml \
                icons/{volume,internet,openai,claude,ram,cpu,battery}.png \
                Pretendard-Medium.otf systemd/agentlab.service.in scripts/install-debian.sh scripts/restore.sh; do
        if [[ ! -s $root/$file ]]; then
            echo "The downloaded archive is missing a required file: $file" >&2
            exit 1
        fi
    done
    if [[ -z ${1:-} && ! -t 0 ]]; then
        bash "$root/scripts/install-debian.sh" </dev/tty
    else
        bash "$root/scripts/install-debian.sh" "$@"
    fi
}

install_agentlab "$@"
