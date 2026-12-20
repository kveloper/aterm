#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C LANG=C LANGUAGE=C
cd -- "$(dirname -- "$0")/.."
unit=/etc/systemd/system/agentlab.service
dropin=/etc/systemd/system/getty@tty1.service.d/90-agentlab.conf
state=/var/lib/agentlab
if [[ $EUID == 0 ]]; then
    echo "Run this script as a regular user with sudo privileges." >&2
    exit 1
fi
if [[ ${1:-} == --restore ]]; then
    exec bash scripts/restore.sh
fi
if [[ ${1:-} != --build-only ]] && { ! grep -qx 'ID=debian' /etc/os-release || [[ ! -d /run/systemd/system || ! -c /dev/tty1 ]] || ! compgen -G '/dev/dri/card*' >/dev/null; }; then
    echo 'This installer requires Debian 13 or later, systemd, tty1, and a DRM device.' >&2
    exit 1
fi
user=$(id -un)
home=$(getent passwd "$user" | cut -d: -f6)
[[ $user =~ ^[a-z_][a-z0-9_-]*$ && $home =~ ^/[a-zA-Z0-9_./-]+$ && $home == "$HOME" ]] || {
    echo "Check your username and home directory path." >&2
    exit 1
}
if [[ ${1:-} != --build-only ]]; then
    echo "On the next boot, agentlab will start on tty1 as $user without a login prompt."
    echo "The graphical desktop will no longer start automatically."
    echo "Anyone with physical access can run commands as $user."
    echo "This will also update any existing agentlab binary and service."
    read -r -p 'Type agentlab to confirm automatic login, or press Enter to cancel > ' answer
    if [[ $answer != agentlab ]]; then
        echo "Installation canceled."
        exit 1
    fi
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
sudo install -Dm644 scripts/restore.sh /usr/local/share/agentlab/restore.sh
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
echo "Installation complete. Reboot to start agentlab."
echo "To restore the previous boot settings, press Ctrl+Alt+F2, log in, and run:"
echo "  bash /usr/local/share/agentlab/restore.sh"
