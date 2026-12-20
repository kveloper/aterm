#!/usr/bin/env bash
# Exercise the bootstrap with a fixture archive, no network or system changes.
set -euo pipefail
repo=$(cd -- "$(dirname -- "$0")/.." && pwd -P)
sandbox=$(mktemp -d)
trap 'rm -rf -- "$sandbox"' EXIT
export HOME="$sandbox/home with spaces" PATH="$sandbox/bin:$PATH" ARCHIVE="$sandbox/source.tar.gz"
export ENTRY="$repo/install.sh"
mkdir -p "$HOME" "$sandbox/bin" "$sandbox/aterm-main" "$sandbox/caller"
cd "$repo"
# Installation runs before the graphical font is available.
if LC_ALL=C grep -n '[^[:print:][:space:]]' install.sh scripts/install-debian.sh scripts/restore.sh; then
    echo "Installer messages must use ASCII." >&2
    exit 1
fi
export LANG=C.UTF-8 LANGUAGE=ko LC_ALL=C.UTF-8
cp -r Cargo.toml Cargo.lock build.rs native src config.toml Pretendard-Medium.otf icons systemd scripts "$sandbox/aterm-main/"
cd "$sandbox"
cat >bin/curl <<'SH'
#!/usr/bin/env bash
set -eu
[[ $LC_ALL == C && $LANG == C && $LANGUAGE == C ]]
while [[ $1 != -o ]]; do shift; done
[[ $3 == https://codeload.github.com/kveloper/aterm/tar.gz/refs/heads/main ]]
cp "$ARCHIVE" "$2"
SH
chmod +x bin/curl
cat >aterm-main/scripts/install-debian.sh <<'SH'
#!/usr/bin/env bash
set -eu
[[ $LC_ALL == C && $LANG == C && $LANGUAGE == C ]]
cd -- "$(dirname -- "$0")/.."
[[ -s Pretendard-Medium.otf && -s src/main.rs ]]
if [[ $# == 0 ]]; then
    [[ -t 0 ]]
    read -r reply
    [[ $reply == agentlab ]]
fi
echo "${1:-interactive}" >>"$HOME/results"
SH
tar -czf "$ARCHIVE" aterm-main
cd caller

# stdin is the script itself, while the installer reads its reply from the PTY.
# The shell inside script(1) expands ENTRY.
# shellcheck disable=SC2016
printf 'agentlab\n' | timeout 10 script -qec 'cat "$ENTRY" | bash' /dev/null
bash -s -- --build-only <"$ENTRY"
cp "$ENTRY" standalone.sh
bash standalone.sh --build-only
diff -u <(printf 'interactive\n--build-only\n--build-only\n') "$HOME/results"
if compgen -G "$HOME/.agentlab-install.*" >/dev/null; then exit 1; fi

# A broken archive or a failed download must never start installation.
tar -czf "$ARCHIVE" -C "$sandbox" aterm-main/scripts
if bash -s -- --build-only <"$ENTRY" 2>/dev/null; then exit 1; fi
if ARCHIVE="$sandbox/missing" bash -s -- --build-only <"$ENTRY" 2>/dev/null; then exit 1; fi
if bash "$ENTRY" --unknown 2>/dev/null; then exit 1; fi
[[ $(wc -l <"$HOME/results") == 3 ]]
if compgen -G "$HOME/.agentlab-install.*" >/dev/null; then exit 1; fi
echo "Installer tests passed."
