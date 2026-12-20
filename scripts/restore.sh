#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C LANG=C LANGUAGE=C

state=/var/lib/agentlab
previous=$(sudo cat "$state/default-target")
[[ $previous =~ ^[A-Za-z0-9_.-]+\.target$ ]] || exit 1
sudo systemctl disable agentlab.service
sudo rm -f -- /etc/systemd/system/getty@tty1.service.d/90-agentlab.conf
sudo systemctl daemon-reload
sudo systemctl set-default "$previous"
sudo rm -f -- "$state/default-target"
echo "Boot settings restored. Reboot to use the previous boot target and tty1 login prompt."
