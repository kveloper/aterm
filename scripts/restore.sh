#!/usr/bin/env bash
set -euo pipefail

state=/var/lib/agentlab
previous=$(sudo cat "$state/default-target")
[[ $previous =~ ^[A-Za-z0-9_.-]+\.target$ ]] || exit 1
sudo systemctl disable agentlab.service
sudo rm -f -- /etc/systemd/system/getty@tty1.service.d/90-agentlab.conf
sudo systemctl daemon-reload
sudo systemctl set-default "$previous"
sudo rm -f -- "$state/default-target"
echo "다음 부팅부터 기존 대상과 tty1 로그인을 사용합니다."
