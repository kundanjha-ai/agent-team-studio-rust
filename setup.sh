#!/usr/bin/env bash
# One-time setup on Linux and Mac: installs what is missing, builds the program and starts it. Safe to run again.
# Run: bash setup.sh [--window] [--no-launch]
#   --window     also build the desktop window; without it the app opens in your browser
#   --no-launch  don't sign in and don't start the app (for testing this script)
cd "$(dirname "$0")" || exit 1
stop() { echo; echo "Setup stopped: $1"; exit 1; }
have() { command -v "$1" >/dev/null 2>&1; }
fetch() { curl --proto '=https' --tlsv1.2 -fsSL "$1" -o "$tmp/$2"; } # an installer, downloaded whole before it runs
window="" launch=1
for a in "$@"; do
  case $a in --window) window=1 ;; --no-launch) launch="" ;; *) stop "it doesn't know the option $a" ;; esac
done
[ -t 0 ] || launch="" # nobody is there to sign in
mac=""; [ "$(uname)" = Darwin ] && mac=1
if [ "$(id -u)" = 0 ] && [ -n "$SUDO_USER" ]; then stop "run it without sudo: bash setup.sh. It asks for your password itself if it needs it."; fi
tmp=$(mktemp -d) || exit 1
trap 'rm -rf "$tmp"' EXIT
export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"

echo "Agent Team Studio setup"
echo "Installs what is missing: a C compiler, Git, Rust (to build the program), Claude Code, and Python only for the skill scanner."
echo "Going on means you accept those programs' licences. To stop, press Ctrl+C."

echo; echo "[1/5] C compiler and Git"
if [ -n "$mac" ]; then
  # cc and git always exist on a Mac: without Apple's tools they only open the question to install them
  if ! xcode-select -p >/dev/null 2>&1; then
    xcode-select --install
    [ -n "$launch" ] || stop "Apple's command line tools are missing."
    echo "  Press Install in the window that opened. Setup goes on by itself when it is done."
    until xcode-select -p >/dev/null 2>&1; do sleep 5; done
  fi
else
  need=""
  have cc || need="$need cc"
  have git || need="$need git"
  have curl || need="$need curl"
  [ -z "$window" ] || pkg-config --exists gtk+-3.0 webkit2gtk-4.1 2>/dev/null || need="$need window"
  if [ -n "$need" ]; then
    if have apt-get; then get="apt-get install -y" cc=build-essential win="pkg-config libgtk-3-dev libwebkit2gtk-4.1-dev"
    elif have dnf; then get="dnf install -y" cc=gcc win="pkgconf-pkg-config gtk3-devel webkit2gtk4.1-devel"
    elif have pacman; then get="pacman -S --needed --noconfirm" cc=base-devel win="pkgconf gtk3 webkit2gtk-4.1"
    else stop "install these with your system's package manager, then run this again:$need"; fi
    pkgs="ca-certificates"
    for n in $need; do
      case $n in cc) pkgs="$pkgs $cc" ;; window) pkgs="$pkgs $win" ;; *) pkgs="$pkgs $n" ;; esac
    done
    sudo=""
    if [ "$(id -u)" != 0 ]; then
      have sudo || stop "ask the owner of this computer to run: $get $pkgs"
      sudo=sudo
      echo "  Linux may ask for your password to install: $pkgs"
    fi
    if have apt-get; then $sudo apt-get update; fi
    # shellcheck disable=SC2086 # a list of words
    $sudo $get $pkgs || stop "could not install: $pkgs (see the message above)."
  fi
fi
echo "  OK"

echo "[2/5] The program (a few minutes the first time)"
min=$(sed -n 's/^rust-version = "1\.\([0-9]*\)".*/\1/p' Cargo.toml)
new_enough() { # is there a Rust that can build this?
  local v; v=$(cargo --version 2>/dev/null) || return 1
  v=${v#cargo 1.}; [ "${v%%.*}" -ge "$min" ] 2>/dev/null
}
if ! new_enough; then
  echo "  Installing Rust (only for you, in ~/.cargo and ~/.rustup)..."
  if ! have rustup; then
    fetch https://sh.rustup.rs rustup.sh || stop "Rust could not be downloaded. Check the internet connection, then run this again."
    # one that came with the system, and is too old, may stay
    RUSTUP_INIT_SKIP_PATH_CHECK=yes sh "$tmp/rustup.sh" -y --profile minimal || stop "Rust could not be installed (see the message above)."
  fi
  hash -r
  if ! new_enough; then
    rustup toolchain install stable --profile minimal || stop "Rust could not be updated (see the message above)."
    export RUSTUP_TOOLCHAIN=stable # your own default stays as it is
  fi
fi
if [ -n "$window" ]; then cargo build --release --locked; else cargo build --release --locked --no-default-features; fi ||
  stop "the program could not be built (see the message above)."
echo "  OK"

echo "[3/5] Skill scanner (NVIDIA SkillSpector: checks every skill before it is added; a separate Python program)"
make_venv() {
  local p
  for p in python3.12 python3.13 python3.14 python3; do
    "$p" -c "import sys; sys.exit(0 if (3,12) <= sys.version_info[:2] <= (3,14) else 1)" 2>/dev/null &&
      "$p" -m venv --clear .scanner >/dev/null 2>&1 && return
  done
  # no Python that fits: uv brings its own and changes nothing in the system
  echo "  Installing Python 3.12 (only for you)..."
  have uv || { fetch https://astral.sh/uv/install.sh uv.sh && UV_UNMANAGED_INSTALL="$tmp/uv" sh "$tmp/uv.sh" >/dev/null && PATH="$tmp/uv:$PATH"; } || return 1
  uv venv -q --clear --seed --python 3.12 .scanner
}
if { .scanner/bin/python -m pip --version >/dev/null 2>&1 || make_venv; } &&
  .scanner/bin/python -m pip install --disable-pip-version-check -q "skillspector>=2.14"; then echo "  OK"
else echo "  Not installed (see the message above). The app works, but can't add skills or build teams until it is: run this again."; fi

echo "[4/5] Claude Code"
if ! have claude; then
  echo "  Installing Claude Code (only for you, in ~/.local)..."
  fetch https://claude.ai/install.sh claude.sh && bash "$tmp/claude.sh"
  hash -r
fi
have claude || stop "Claude Code is missing. Install it from https://claude.com/claude-code, then run this again."
echo "  OK"

echo "[5/5] Sign in to Claude"
if [ -z "$launch" ]; then
  echo "  Skipped. Run 'claude' once to sign in."
  echo; echo "Setup done. Start the app with: bash start.sh"
  exit 0
fi
if ! claude auth status >/dev/null 2>&1; then
  echo "  Your browser opens: sign in with your own Claude account."
  claude auth login
  claude auth status >/dev/null 2>&1 || stop "not signed in to Claude yet. Run this again to retry."
fi
echo "  OK"
echo; echo "Setup done. The app is starting. Next time, run: bash start.sh${window:+ --window}"
rm -rf "$tmp"
exec bash start.sh ${window:+--window}
