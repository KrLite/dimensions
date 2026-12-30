"""Check the Git index, never the developer's working files. Run from the repo root."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib


def git(*args, data=None):
    return subprocess.check_output(["git", *args], input=data)


def versions(root):
    rust = tomllib.loads((root / "app/rust/rust-toolchain.toml").read_text("utf-8"))
    mise = tomllib.loads((root / "mise.toml").read_text("utf-8"))
    return rust["toolchain"]["channel"], mise["tools"]["flutter"]


def run(cwd, tool, *args, capture=False):
    command = shutil.which(tool)  # Resolve Flutter's .bat launchers on Windows.
    if not command:
        raise SystemExit(f"Missing quality tool: {tool}")
    if not capture:
        print(f"+ {tool} {args[0]}", flush=True)
    return subprocess.run(
        [command, *args], cwd=cwd, check=True, text=True,
        stdout=subprocess.PIPE if capture else None,
    ).stdout


def check_rust(workspace):
    run(workspace, "cargo", "fmt", "--all", "--check")
    run(workspace, "cargo", "clippy", "--workspace", "--all-targets", "--locked",
        "--", "-D", "warnings")
    run(workspace, "cargo", "test", "--workspace", "--locked")


def check_strings(app):
    output = app / "lib/i18n"
    # A generator that silently skips a locale must not leave its old output in place.
    staged = {file: file.read_bytes() for file in output.rglob("*.g.dart")}
    for file in staged:
        file.unlink()
    run(app, "dart", "run", "slang")
    generated = {file: file.read_bytes() for file in output.rglob("*.g.dart")}
    if not generated.get(output / "strings.g.dart") or staged != generated:
        raise SystemExit("Stale translations: run `dart run slang` in app/ and stage lib/i18n/.")


def test_targets(app, changes):
    # Helpers, deletions and production changes can affect any suite.
    for path in changes:
        if not path.startswith("app/test/") or not path.endswith("_test.dart"):
            return []
        if not (app.parent / path).is_file():
            return []
    return [path.removeprefix("app/") for path in changes]


def check_flutter(app, version, changes):
    sdk = json.loads(run(app, "flutter", "--version", "--machine", capture=True))
    if sdk["frameworkVersion"] != version:
        raise SystemExit(f"Use Flutter {version} from mise.toml")
    dart = run(app, "dart", "--version", capture=True).split()[3]
    if dart != sdk["dartSdkVersion"].split()[0]:
        raise SystemExit(f"Use the Dart SDK bundled with Flutter {version}")

    sources = [
        path.relative_to(app).as_posix()
        for path in app.rglob("*.dart")
        if not path.is_relative_to(app / "lib/src/rust") and not path.name.endswith(".g.dart")
    ]
    run(app, "flutter", "pub", "get", "--enforce-lockfile")
    run(app, "dart", "format", "--output=none", "--set-exit-if-changed", *sources)
    check_strings(app)
    run(app, "flutter", "analyze", "--no-pub", "--fatal-infos")
    run(app, "flutter", "test", "--no-pub", *test_targets(app, changes))
    if os.name == "posix" and (not changes or any(p.startswith((
        "app/lib/src/rust/", "app/rust/", "app/tool/native_library", "app/tool/preview.dart",
        "crates/dimensions-core/src/library", "app/lib/library", "app/lib/packs.dart",
    )) for p in changes)):
        run(app, "dart", "tool/native_library.dart")


def check_diff(base):
    if base is not None and not base.strip("0"):
        # A new branch or manual workflow has no push base. Check the tip commit.
        parents = git("rev-list", "--parents", "-1", "HEAD").split()
        if len(parents) > 1:
            base = parents[1].decode()
        else:
            base = git("hash-object", "-t", "tree", "--stdin", data=b"").decode().strip()
    subprocess.run(
        ["git", "diff", "--cached", "--check", *([base] if base else []), "--"], check=True
    )
    if not git("ls-files", "--stage", "--", ".githooks/pre-commit").startswith(b"100755 "):
        raise SystemExit("Stage an executable hook: git add --chmod=+x .githooks/pre-commit")


def check_index(staged, base):
    check_diff(base)
    paths = git("diff", "--cached", "--no-renames", "--name-only", "-z")
    changes = [os.fsdecode(p) for p in paths.split(b"\0") if p]
    full = not staged or any(
        p.startswith((".cargo/", ".githooks/", ".github/workflows/", "scripts/"))
        or p in {"mise.toml", "rustfmt.toml", ".editorconfig", "app/rust/rust-toolchain.toml"}
        for p in changes
    )
    workspace = full or any(p.startswith(("Cargo.", "crates/", "app/rust/")) for p in changes)
    icons = full or any(p.startswith("app/tool/icons/") for p in changes)
    flutter = full or any(
        p.startswith("app/") and not p.startswith("app/tool/icons/") for p in changes
    )
    if not (workspace or icons or flutter):
        return

    with tempfile.TemporaryDirectory(prefix="dimensions-") as directory:
        root = Path(directory)
        git(
            "-c", "core.autocrlf=false", "checkout-index", "--all", "--ignore-skip-worktree-bits",
            f"--prefix={root.as_posix()}/",
        )
        app = root / "app"
        if flutter and not (
            (app / "slang.yaml").is_file() and any(p.is_file() for p in (app / "i18n").glob("*"))
        ):
            raise SystemExit("Missing app/slang.yaml or app/i18n catalogs")

        # Child Git commands must not inherit the commit's index or work tree.
        git_dir = Path(os.fsdecode(git("rev-parse", "--absolute-git-dir").rstrip(b"\n")))
        for name in git("rev-parse", "--local-env-vars").decode().splitlines():
            os.environ.pop(name, None)
        os.environ["CARGO_TARGET_DIR"] = str(git_dir / "quality-target")
        rust, sdk = versions(root)
        os.environ["RUSTUP_TOOLCHAIN"] = rust
        if run(root, "rustc", "--version", capture=True).split()[1] != rust:
            raise SystemExit(f"Use Rust {rust} from app/rust/rust-toolchain.toml")
        if workspace:
            check_rust(root)
        if icons:
            check_rust(app / "tool/icons")
        if flutter:
            check_flutter(app, sdk, [] if full else changes)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--staged", action="store_true", help="only check affected projects")
    mode.add_argument("--base", help="CI diff base for the full index check")
    mode.add_argument("--versions", action="store_true", help="print tool pins for CI")
    args = parser.parse_args()
    if args.versions:
        rust, flutter = versions(Path.cwd())
        print(f"rust={rust}\nflutter={flutter}")
    else:
        check_index(args.staged, args.base)


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        raise SystemExit(f"Quality check failed: {error.cmd[0]} {error.cmd[1]} ({error.returncode})") from None
