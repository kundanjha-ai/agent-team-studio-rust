# Agent Team Studio (Rust)

[![Tests](https://github.com/kundanjha-ai/agent-team-studio-rust/actions/workflows/tests.yml/badge.svg)](https://github.com/kundanjha-ai/agent-team-studio-rust/actions/workflows/tests.yml)
[![MIT licence](https://img.shields.io/badge/licence-MIT-blue.svg)](LICENSE)

**Build your own AI team on your PC. No code needed, and it asks you before risky steps.**

Say what your work is. The Studio designs a team of AI agents for it, and the team plans, does and checks your tasks while you watch
on a board. One Rust program for **Windows, Linux and Mac**, with your own Claude Code login. No API key is needed.

This is the Rust version of the Python Agent Team Studio: the same screens, features and rules.

![Demo: describe the work, get a team, give it a task, approve a risky step, get the result](docs/demo.gif)

*Recorded in the Python version, which has the same screens. The AI's answers and token numbers are sample data, and the recording is
sped up. Real design and work take minutes and use more tokens.*

## What it does

- **Creates teams:** answer a few questions, check the design, and it builds the agents.
- **Solo tasks:** give one agent a small job, without making a team.
- **My tasks:** your own requests and your own list, apart from the tasks the lead makes, with the time of every step.
- **Several codes in one job:** for example two boards of one product, with one task per code, and one button to merge them together.
- **Plans and works:** a lead splits your request into tasks, agents do them, and a reviewer checks the results.
- **Asks first:** risky steps wait for your OK. It never merges or pushes code by itself.
- **Shows everything:** a task board, a live pipeline, chats, meetings, token use and limits.
- **Works with your tools:** Git branches per request, Jira, schedules, and tests for your team.
- **Checks skills:** every added skill is scanned, and one that fails can't be installed.

## Start

Get the code: press **Code → Download ZIP** and unzip it, or:

```bash
git clone https://github.com/kundanjha-ai/agent-team-studio-rust.git
cd agent-team-studio-rust
```

**Windows 10 or 11:** double-click `setup.bat`. It installs what is missing, builds the program and starts it. Next time, use
**Agent Team Studio (Rust)** on your desktop, or `start.bat`.

**Linux:** needs [Rust](https://rustup.rs) 1.92 or newer, a C compiler and [Claude Code](https://claude.com/claude-code) (run `claude` once to sign in).

```bash
sudo apt install build-essential git python3 python3-venv
bash setup.sh
bash start.sh
```

The app opens in your browser at http://127.0.0.1:8090. For a desktop window: `sudo apt install libgtk-3-dev libwebkit2gtk-4.1-dev`,
then `bash setup.sh --window` and `bash start.sh --window`.

**Mac (new, not tried much yet):** needs [Rust](https://rustup.rs) 1.92 or newer, Python 3.12 or newer and [Claude Code](https://claude.com/claude-code)
(run `claude` once to sign in).

```bash
xcode-select --install
brew install python
bash setup.sh
bash start.sh
```

It opens in your browser, as on Linux. The first time you browse for a folder or sign in to an AI, macOS may ask for permission.

| Option | What it does |
|---|---|
| `--browser` | Use your web browser instead of the window (Linux and Mac: the default) |
| `--window` | Linux and Mac: open the desktop window (build it with `bash setup.sh --window`) |
| `--no-open` | Don't open the browser |
| `STUDIO_PORT` | Another port than 8090. If a port is taken, the next free one of ten is used |
| `STUDIO_DB` | Another database file than `data/studio.db` |

[.env.example](.env.example) lists every environment variable.

The [user guide](docs/GUIDE.md) shows the rest: your first team, tasks, approvals, schedules, tests, Jira and Git.

## Programs it uses

The app itself is Rust. It starts these programs, which are not:

- **Claude Code** runs the agents. Codex, Gemini and OpenCode are optional.
- **Git** for branches, and `gh` if you have it, for GitHub.
- **NVIDIA SkillSpector** checks every skill before it is added. It is a Python program and lives in `.scanner/`. Without it the app
  works, but can't add skills or build teams.

## Coming from the Python Studio

Both can run side by side: they have their own data and ports. Add your teams with **New team → Import an existing team**. A team
that is in both shares its folder, so start it in only one of them. Never point both at the same database.

## Folders

```
src/              the logic; src/web/ has the screens, one file per page
assets/           styles, the small page script, icons
plugin/           the built-in Agent Creator skill
docs/             the user guide
scripts/          Windows setup
data/             your teams, tasks and settings: made on first start, never in Git
```

## Help and contributing

- Found a bug or have an idea? Open an [issue](https://github.com/kundanjha-ai/agent-team-studio-rust/issues/new/choose).
- Want to change something? [Contributing](CONTRIBUTING.md) shows how to set up, test and send a pull request.
- Found a security problem? Don't open an issue: see [Security](SECURITY.md).

```bash
cargo test        # the logic with a fake AI, then every page and window is opened (no tokens, no network)
```

## Your data and safety

- Your teams, tasks, chats and settings are saved on your computer in `data/`. There is no server of ours and no tracking.
- The app does go online: the AI you choose receives what its agents read and write, the pages load their fonts from Google, and
  skills, Git and Jira contact GitHub, your Git host and Jira when you use them.
- The app only accepts connections from your own computer and has no login page, so don't open its port to a network.
- Agents ask before risky actions, and every new skill is checked before it is added. This lowers the risk but is not a sandbox:
  agents run commands with your user's rights.

## Licence

[MIT](LICENSE): you may use, change and share it, also in paid products, if you keep the licence text. There is no warranty.
Icons and libraries: [third-party notices](THIRD_PARTY_NOTICES.md).
