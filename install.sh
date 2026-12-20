#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")"
unit=/etc/systemd/system/agentlab.service
dropin=/etc/systemd/system/getty@tty1.service.d/90-agentlab.conf
state=/var/lib/agentlab
if [[ $EUID == 0 ]]; then
    echo "sudo 사용이 가능한 일반 계정으로 실행하세요." >&2
    exit 1
fi
if [[ ${1:-} == --restore ]]; then
    previous=$(sudo cat "$state/default-target")
    [[ $previous =~ ^[A-Za-z0-9_.-]+\.target$ ]] || exit 1
    sudo systemctl disable agentlab.service
    sudo rm -f -- "$dropin"
    sudo systemctl daemon-reload
    sudo systemctl set-default "$previous"
    sudo rm -f -- "$state/default-target"
    echo "다음 부팅부터 기존 대상과 tty1 로그인을 사용합니다."
    exit 0
fi
if [[ ${1:-} != --build-only ]] && { ! grep -qx 'ID=debian' /etc/os-release || [[ ! -d /run/systemd/system || ! -c /dev/tty1 ]] || ! compgen -G '/dev/dri/card*' >/dev/null; }; then
    echo 'Debian 13 이상, systemd, tty1과 DRM 장치가 필요합니다.' >&2
    exit 1
fi
user=$(id -un)
home=$(getent passwd "$user" | cut -d: -f6)
[[ $user =~ ^[a-z_][a-z0-9_-]*$ && $home =~ ^/[a-zA-Z0-9_./-]+$ && $home == "$HOME" ]] || {
    echo "사용자 이름과 홈 경로를 확인하세요." >&2
    exit 1
}
if [[ ${1:-} != --build-only ]]; then
    echo "다음 부팅부터 GUI 대신 tty1에서 $user 계정의 agentlab이 로그인 화면 없이 시작됩니다."
    echo "물리적으로 접근하는 누구나 이 계정으로 명령을 실행할 수 있습니다."
    echo "기존 바이너리와 서비스는 업데이트됩니다. 복구는 tty2에서 bash install.sh --restore 를 사용하세요."
    read -r -p '계속하려면 agentlab 입력 > ' answer
    [[ $answer == agentlab ]] || exit 1
fi
sudo apt-get update
sudo apt-get install -y --no-remove --no-install-recommends \
    build-essential cargo rustc pkg-config ca-certificates libsdl3-dev libsdl3-image-dev \
    libfreetype-dev libharfbuzz-dev libhangul-dev libhangul-data mupdf-tools
SDL_VIDEO_DRIVER=dummy cargo test --locked -- --include-ignored
cargo build --release --locked
if [[ ${1:-} == --build-only ]]; then exit 0; fi
writer=libreoffice-writer-nogui
if dpkg-query -W -f='${db:Status-Status}' libreoffice-writer 2>/dev/null | grep -qx installed; then
    writer=libreoffice-writer
fi
sudo apt-get install -y --no-remove --no-install-recommends \
    libgl1-mesa-dri libegl-mesa0 libgles2 libgbm1 libdrm2 libpam-systemd dbus-user-session \
    network-manager wpasupplicant polkitd pipewire-audio wireplumber alsa-utils \
    mpv pandoc "$writer" fonts-noto-cjk nodejs npm git
export PATH="$HOME/.local/bin:/usr/local/bin:/usr/bin:/bin:/usr/local/sbin:/usr/sbin:/sbin"
if ! command -v codex >/dev/null; then
    npm install --prefix "$HOME/.local" -g @openai/codex
fi
if ! command -v claude >/dev/null; then
    npm install --prefix "$HOME/.local" -g @anthropic-ai/claude-code
fi
codex --version
claude --version
for group in input video render audio netdev; do getent group "$group" >/dev/null; done
sudo install -Dm755 "${CARGO_TARGET_DIR:-target}/release/agentlab" /usr/local/bin/agentlab
sudo install -Dm644 Pretendard-Medium.otf /usr/local/share/agentlab/Pretendard-Medium.otf
mkdir -p "$HOME/.config/agentlab"
if [[ ! -e $HOME/.config/agentlab/config.toml ]]; then
    install -m600 config.toml "$HOME/.config/agentlab/config.toml"
fi
tmp=$(mktemp -d)
trap 'rm -f -- "$tmp/agentlab.service" "$tmp/getty.conf"; rmdir "$tmp"' EXIT
sed -e "s|@USER@|$user|g" -e "s|@HOME@|$home|g" systemd/agentlab.service.in >"$tmp/agentlab.service"
systemd-analyze verify "$tmp/agentlab.service"
sudo install -d -m755 "$state"
if ! sudo test -e "$state/default-target"; then
    systemctl get-default | sudo tee "$state/default-target" >/dev/null
fi
sudo install -m644 "$tmp/agentlab.service" "$unit"
printf '[Unit]\nConditionPathExists=!%s/default-target\n' "$state" >"$tmp/getty.conf"
sudo install -Dm644 "$tmp/getty.conf" "$dropin"
sudo systemctl daemon-reload
sudo systemctl enable NetworkManager.service agentlab.service
sudo systemctl set-default multi-user.target
echo "설치 완료. 재부팅하면 agentlab이 시작됩니다. Ctrl+Alt+F2로 복구용 로그인 화면을 열 수 있습니다."
