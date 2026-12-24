#!/usr/bin/env bash
# One-time setup on Linux and Mac. Safe to run again: it only adds what is missing. Run: bash setup.sh [--window]
# --window also builds the desktop window (on Linux it needs the GTK and WebKit packages); without it the app opens in your browser.
cd "$(dirname "$0")" || exit 1
stop() { echo; echo "Setup stopped: $1"; exit 1; }
on() { if [ "$(uname)" = Darwin ]; then echo "$1"; else echo "$2"; fi; } # the Mac text, or the Linux one
command -v cargo >/dev/null || PATH="$HOME/.cargo/bin:$PATH"

echo "[1/3] The program (a few minutes the first time)"
command -v cargo >/dev/null || stop "Rust is missing. Install it from https://rustup.rs, then run this again."
command -v cc >/dev/null || stop "A C compiler is missing. $(on "Run: xcode-select --install" "Ubuntu, Debian, Raspberry Pi: sudo apt install build-essential   Fedora: sudo dnf install gcc")"
if [ "$1" = "--window" ]; then
  cargo build --release --locked || stop "the program could not be built. $(on "See the message above." "The window needs: sudo apt install libgtk-3-dev libwebkit2gtk-4.1-dev")"
else
  cargo build --release --locked --no-default-features || stop "the program could not be built (see the message above)."
fi
echo "  OK"

echo "[2/3] Skill scanner (NVIDIA SkillSpector: checks every skill before it is added; a separate Python program)"
PY=""
for p in python3.12 python3.13 python3.14 python3; do
  "$p" -c "import sys; sys.exit(0 if (3,12) <= sys.version_info[:2] <= (3,14) else 1)" 2>/dev/null && { PY=$p; break; }
done
if [ -n "$PY" ] && { .scanner/bin/python -c "import sys" 2>/dev/null || "$PY" -m venv --clear .scanner; } &&
   .scanner/bin/python -m pip install --disable-pip-version-check -q "skillspector>=2.14"; then echo "  OK"
else echo "  Not installed: it needs Python 3.12 or newer ($(on "Homebrew: brew install python" "Ubuntu, Debian: sudo apt install python3 python3-venv")). The app works, but can't add skills or build teams until it is."; fi

echo "[3/3] Other programs"
command -v git >/dev/null || echo "  Git is missing. $(on "Run: xcode-select --install" "Ubuntu, Debian, Raspberry Pi: sudo apt install git")"
command -v claude >/dev/null || echo "  Claude Code is missing. Install it from https://claude.com/claude-code, then run 'claude' once to sign in."
echo; echo "Setup done. Start the app with: bash start.sh"
