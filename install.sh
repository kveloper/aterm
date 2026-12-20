#!/usr/bin/env bash
# Keep the entry point last so a truncated download cannot start the installer.
set -euo pipefail

install_agentlab() {
    local script=${BASH_SOURCE[0]:-} root
    if (( $# > 1 )) || [[ ${1:-} != "" && $1 != --build-only && $1 != --restore ]]; then
        echo '사용법: bash install.sh [--build-only | --restore]' >&2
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
        echo "설치 확인을 위해 대화형 터미널에서 실행하세요." >&2
        exit 1
    fi
    # Build under HOME because /tmp may be a small tmpfs or mounted noexec.
    work=$(mktemp -d -- "$HOME/.agentlab-install.XXXXXXXX")
    trap 'rm -rf -- "$work"' EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM
    trap 'exit 129' HUP

    echo "GitHub에서 agentlab 소스와 폰트를 다운로드합니다."
    curl -qfsSL --proto '=https' --proto-redir '=https' --retry 3 \
        -o "$work/source.tar.gz" https://codeload.github.com/kveloper/aterm/tar.gz/refs/heads/main
    mkdir "$work/source"
    tar -xzf "$work/source.tar.gz" -C "$work/source" --strip-components=1 --no-same-owner
    root="$work/source"
    for file in Cargo.toml Cargo.lock build.rs native/display.c src/main.rs config.toml \
                Pretendard-Medium.otf systemd/agentlab.service.in scripts/install-debian.sh scripts/restore.sh; do
        if [[ ! -s $root/$file ]]; then
            echo "다운로드한 압축 파일에 $file 파일이 없습니다." >&2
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
