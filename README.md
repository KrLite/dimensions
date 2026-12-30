<img src="docs/obsidian.png" width="112" alt="">

# Dimensions

**Work in Progress (WIP)** — Features and platform support are still evolving.

Dimensions is a desktop launcher and workspace for Minecraft: Java Edition. It brings instances, worlds, and servers into one library so you can switch between playing, building modpacks, and testing mods.

## Features

- Create isolated instances with a choice of Minecraft versions and mod loaders, or start from a modpack.
- Manage mods, check dependencies before launch, and inspect logs when something goes wrong.
- Browse worlds across instances, back up saves, and join servers with a preferred instance and account.
- Follow a running game from its session tab, with logs and recovery after launcher restarts.

The [first-release specification](docs/Dimensions-SPEC-v0.4.md) and [architecture plan](docs/Dimensions-Architecture.md) describe the work toward integrated game tabs and independent instance branches.

## Technology

Flutter and Prism UI power the desktop interface. A Rust core handles installation, accounts, game sessions, and save management. The two communicate through `flutter_rust_bridge`.

## Development

Use Python 3.11+, JDK 17, Flutter 3.50.4 (`mise.toml`) with its bundled Dart, and Rust 1.100.0 (`app/rust/rust-toolchain.toml`). From the repository root, set up each clone once:

```sh
rustup toolchain install 1.100.0 --profile minimal --component rustfmt,clippy --no-self-update
(cd app && flutter pub get --enforce-lockfile)
git config --local core.hooksPath .githooks
```

Stage changes before checking. `python3 scripts/quality.py --staged` runs the commit gate: Git whitespace and conflict checks, then formatting, linting and tests for affected projects. It checks a temporary copy of the index, so unstaged edits cannot fix a failing commit. `python3 scripts/quality.py` checks all projects, as CI does on Linux, macOS and Windows. Require all three Quality jobs before merging; local hooks can be bypassed.

Follow `.editorconfig`, rustfmt, Clippy and Flutter lints. Fix warnings rather than suppressing them. Edit translations in `app/i18n/`, not generated Dart. Run `dart run slang` from `app/` with `slang.yaml` and stage the catalogs and `lib/i18n/` together. Checks regenerate the bindings and reject drift.

### Local UI review with Ply

Use a local Ply checkout (Node 22.12+, `PLY_CLI` defaults to `../ply/dist/matrix-cli.js`). After building the macOS debug app, run these from the repository root with fresh output paths. For other builds pass `--icons` pointing to the packaged icons directory.

```sh
python3 scripts/ply.py target/ply/before
# After the UI change, on the same platform and SDK:
python3 scripts/ply.py target/ply/after
node "${PLY_CLI:-../ply/dist/matrix-cli.js}" agent target/ply/before target/ply/after --plan
```

The ordinary Flutter test also runs without Ply and writes no screenshots. The visual run uses deterministic local fonts, a synthetic library and the real Workspace. Compare like with like: use a separate pair of window-only capture directories for desktop builds, named `<theme>/<width>x<height>/<scene>.png` using the actual PNG dimensions. Check the window, input, system fonts and overlays on a desktop too. Keep only non-sensitive local evidence in ignored `target/ply/`; never publish screenshots, review links or reviewer notes.

Resolve missing or deferred evidence and functional failures before sign-off. Remove `--plan` to start a loopback review when needed. Only the reviewer submits decisions. Re-run the plan from the same checkout to check remembered decisions; `--fresh` requests a new review. A remembered rejection still needs a fix. Inspect the affected scene again after changes.

## License

Dimensions is licensed under the [GNU General Public License v3.0](LICENSE). Third-party assets remain subject to their respective licenses.
