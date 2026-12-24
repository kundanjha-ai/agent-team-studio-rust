# Contributing

Thank you for helping. Small, focused changes are easiest to review. Please follow the [code of conduct](CODE_OF_CONDUCT.md).

- **Found a bug or have an idea?** Open an [issue](https://github.com/kundanjha-ai/agent-team-studio-rust/issues/new/choose).
- **Found a security problem?** Don't open an issue: see [Security](SECURITY.md).
- **Bigger change?** Open an issue first, so we agree on it before you do the work.

## Set up

You need [Rust](https://rustup.rs) 1.92 or newer and Git. On Windows, also Microsoft's C++ build tools; on Linux, a C compiler
(`sudo apt install build-essential`). You don't need an AI account to build or test.

1. Press **Fork** at the top of the project page to get your own copy.
2. Download your copy and connect it to this project:

   ```bash
   git clone https://github.com/<your GitHub name>/agent-team-studio-rust.git
   cd agent-team-studio-rust
   git remote add upstream https://github.com/kundanjha-ai/agent-team-studio-rust.git
   ```
3. Run it in your browser: `cargo run --no-default-features`. Your data goes into `data/`, which Git ignores.

The desktop window is the default build. On Linux it needs `sudo apt install libgtk-3-dev libwebkit2gtk-4.1-dev`; without them,
add `--no-default-features` to the cargo commands.

## Where to change what

| You want to change | Look in |
|---|---|
| A page | `src/web/`: one file per screen, for example `src/web/schedules.rs` |
| Parts used on several pages | `src/web/common.rs`, `src/web/html.rs` |
| Colours, layout, page behaviour | `assets/app.css`, `assets/app.js` |
| How tasks run, reviews, the scheduler | `src/work.rs` |
| How Claude Code and other AIs are started | `src/engine.rs`, `src/ai.rs` |
| Auto-approval | `src/auto.rs` |
| The database | `src/db.rs` |
| Setup | `scripts/setup.ps1` (Windows), `setup.sh` (Linux and Mac) |

## Send a change

1. Start from the newest code: `git fetch upstream && git switch -c fix/short-name upstream/main`.
   Name branches `feature/…`, `fix/…` or `docs/…`.
2. Make the change. When you change logic, add a small check to `src/selftest.rs` or beside the code.
3. Run the same checks as GitHub. They use a fake AI and an empty temporary database: no tokens, no network, your data is not touched.

   ```bash
   cargo fmt --check
   cargo clippy --all-targets -- -D warnings
   cargo test
   ```
4. Commit, then upload the branch to your fork: `git push -u origin fix/short-name`.
5. Open a pull request to `main` that says what changed and why. For a visible change, add a screenshot.

GitHub runs the checks on Windows and Linux for every pull request, also from forks. The Mac check is started by hand (Actions → Mac). They need no secrets, and the check named
**passed** must be green before a merge. For your first pull
request, a maintainer may have to start them.

## Rules

- **Never commit** `data/`, databases, `.env`, accounts, keys or tokens. Check `git status` before each commit.
- Keep it working on Windows, Linux **and** Mac: use `Path` for paths, and don't call Windows-only programs without another way for Linux.
- Put text from users, agents and files on a page only through the helpers in `src/web/html.rs`, which escape it.
- Avoid new dependencies. If you need one, say why in the pull request.
- Don't loosen the safety limits (the `NEVER` list in `src/auto.rs`, the skill check in `src/scan.rs`) without discussing it in an issue first.
- Your change is shared under the project's [MIT licence](LICENSE).
