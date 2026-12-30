#!/usr/bin/env bash
# Starts Agent Team Studio from wherever this folder is. Opens in your web browser at http://127.0.0.1:8090
cd "$(dirname "$0")" || exit 1
PATH="$PATH:$HOME/.local/bin:$HOME/.cargo/bin" # Claude Code and Rust, if setup.sh just installed them
APP=target/release/agent-team-studio
[ -x "$APP" ] || { echo "The program is not built yet. Run: bash setup.sh"; exit 1; }
exec "$APP" "$@"
