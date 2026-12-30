#!/usr/bin/env python3
"""Run Dimensions on Linux ARM64 with Docker, Python 3.11+ and the pinned Flutter SDK.

  python3 app/tool/linux.py --smoke target/linux.png
  python3 app/tool/linux.py [--preview]

At the prompt: r reloads lib/, R restarts Dart, s PATH captures the window,
q exits. Relaunch after native, binding, dependency or asset changes. Builds
use Docker's local cache. No mounts; application data dies with the container.
"""

import argparse
import json
import os
from pathlib import Path
import queue
import shutil
import subprocess as sp
import sys
import tarfile
import tempfile
import threading
import tomllib
import uuid

ROOT = Path(__file__).resolve().parents[2]
PLATFORM = "linux/arm64"


def source(entry):
    if entry.isreg() or entry.isdir():
        if not Path(entry.name).name.startswith("."):
            return entry
    return None


def build():
    version = tomllib.loads((ROOT / "mise.toml").read_text())["tools"]["flutter"]
    rust = tomllib.loads((ROOT / "app/rust/rust-toolchain.toml").read_text())["toolchain"]["channel"]
    flutter = os.getenv("FLUTTER_ROOT")
    if flutter:
        sdk = Path(flutter)
    elif binary := shutil.which("flutter"):
        sdk = Path(binary).resolve().parents[1]
    else:
        sys.exit(f"Set FLUTTER_ROOT to an initialized Flutter {version} SDK.")
    manifest = sdk / "bin/cache/flutter.version.json"
    if not manifest.is_file() or json.loads(manifest.read_text())["frameworkVersion"] != version:
        sys.exit(f"Set FLUTTER_ROOT to an initialized Flutter {version} SDK.")

    # Send only build inputs, not the checkout, host package caches or platform binaries.
    with tempfile.TemporaryDirectory() as tmp, tempfile.TemporaryFile() as context:
        with tarfile.open(fileobj=context, mode="w:gz", compresslevel=1) as tar:
            tar.add(ROOT / "app/tool/linux/Dockerfile", "Dockerfile")
            for path in (
                "bin/cache/flutter.version.json", "bin/cache/engine.stamp", "bin/cache/engine.realm",
                "bin/internal", "packages/flutter_tools/bin", "packages/flutter_tools/lib",
                "packages/flutter_tools/packages", "packages/flutter_tools/templates",
                "packages/flutter_tools/static", "packages/flutter_tools/pubspec.yaml",
                "packages/flutter_tools/pubspec.lock",
            ):
                tar.add(sdk / path, f"flutter/{path}", filter=source)
            for package in ("flutter", "flutter_localizations", "flutter_test", "flutter_web_plugins"):
                for part in ("lib", "pubspec.yaml"):
                    path = f"packages/{package}/{part}"
                    tar.add(sdk / path, f"flutter/{path}", filter=source)
            for path in (
                "Cargo.toml", "Cargo.lock", "crates/dimensions-core/Cargo.toml",
                "crates/dimensions-core/build.rs", "crates/dimensions-core/src", "crates/dimensions-core/java",
                "app/pubspec.yaml", "app/pubspec.lock", "app/hook", "app/rust", "app/assets", "app/lib",
                "app/linux/CMakeLists.txt", "app/linux/runner", "app/linux/flutter/CMakeLists.txt",
                "app/tool/icons/Cargo.toml", "app/tool/icons/Cargo.lock", "app/tool/icons/icons.cmake",
                "app/tool/icons/Dimensions.svg", "app/tool/icons/src", "app/tool/icons/blocks",
                "app/tool/linux/session.sh",
            ):
                tar.add(ROOT / path, path, filter=source)
        context.seek(0)
        image = Path(tmp) / "image"
        sp.run(["docker", "build", "--platform", PLATFORM, "--iidfile", image,
                "--build-arg", f"RUST_VERSION={rust}", "-"], stdin=context,
               env={**os.environ, "BUILDX_GIT_INFO": "false"}, check=True)
        return image.read_text().strip()


def messages(stream, events):
    for line in stream:
        if line.startswith("[{"):
            for message in json.loads(line):
                if message.get("event") == "app.log":
                    print(message["params"]["log"], flush=True)
                elif message.get("event") in ("app.started", "app.debugPort", "app.stop") or "id" in message:
                    events.put(message)
        else:
            print(line, end="", flush=True)
    events.put(None)


def run(image, args):
    name = "dimensions-" + uuid.uuid4().hex[:12]
    network = ["-p", "127.0.0.1::6080"] if args.preview else ["--network=none"]
    command = ["docker", "run", "--platform", PLATFORM, "--rm", "--init", "-i", "--name", name,
               *network, image]
    if args.preview:
        command.append("preview")
    events = queue.Queue()

    def receive():
        event = events.get(timeout=120)
        if not event or event.get("event") == "app.stop":
            sys.exit(f"Flutter stopped: {event}")
        return event

    def execute(*cmd, **kwargs):
        return sp.check_output(["docker", "exec", "-i", name, *cmd], **kwargs)

    with sp.Popen(command, stdin=sp.PIPE, stdout=sp.PIPE, text=True) as proc:
        threading.Thread(target=messages, args=(proc.stdout, events), daemon=True).start()
        try:
            app = service = None
            while not (app and service):
                event = receive()
                if event["event"] == "app.started":
                    app = event["params"]["appId"]
                elif event["event"] == "app.debugPort":
                    service = event["params"]["wsUri"].replace("ws://", "http://").removesuffix("ws")
            vm = json.loads(execute("curl", "-fsS", service + "getVM"))["result"]
            if (vm["operatingSystem"], vm["targetCPU"]) != ("linux", "arm64"):
                sys.exit("Expected the Linux ARM64 VM")
            print(name, vm["version"], flush=True)
            window = execute("timeout", "60", "xdotool", "search", "--sync", "--onlyvisible",
                             "--name", "^Dimensions").decode().splitlines()[0]
            pid = execute("xdotool", "getwindowpid", window).decode().strip()
            for lib in ("dimensions_bridge", "file_selector_linux_plugin", "url_launcher_linux_plugin",
                        "video_player_linux_plugin"):
                execute("grep", "-qF", f"/lib{lib}.so", f"/proc/{pid}/maps")
            if args.preview:
                address = sp.check_output(["docker", "port", name, "6080/tcp"], text=True).strip()
                print(f"http://{address}/vnc.html?autoconnect=true&resize=scale", flush=True)

            request = 0
            while True:
                line = f"s {args.smoke}" if args.smoke else input("r reload · R restart · s PATH · q quit > ").strip()
                if line == "q":
                    break
                if line.startswith("s "):
                    png = execute("import", "-silent", "-window", window, "png:-")
                    path = Path(line[2:].strip())
                    path.parent.mkdir(parents=True, exist_ok=True)
                    with path.open("xb") as output:
                        output.write(png)
                    print(path)
                    if args.smoke:
                        break
                elif line in ("r", "R"):
                    with tempfile.TemporaryFile() as files:
                        with tarfile.open(fileobj=files, mode="w") as tar:
                            tar.add(ROOT / "app/lib", "lib", filter=source)
                        files.seek(0)
                        execute("bash", "-ec", """
                            stage=$(mktemp -d)
                            trap 'rm -rf "$stage"' EXIT
                            tar -xf - -C "$stage"
                            # Generated dispatch IDs must match the loaded Rust library.
                            diff -qr lib/src/rust "$stage/lib/src/rust" >&2 || {
                                echo 'Native bindings changed. Quit and rebuild.' >&2; exit 1;
                            }
                            rsync -rc --delete "$stage/lib/" lib/
                        """, stdin=files)
                    request += 1
                    print(json.dumps([{"id": request, "method": "app.restart",
                                       "params": {"appId": app, "fullRestart": line == "R"}}]),
                          file=proc.stdin, flush=True)
                    response = receive()
                    print(response.get("result", response), flush=True)
        finally:
            if proc.poll() is None:
                sp.run(["docker", "stop", "-t", "3", name], stdout=sp.DEVNULL)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--smoke", metavar="PNG", help="verify the VM and native libraries, save a fresh PNG and exit")
    parser.add_argument("--preview", action="store_true", help="publish interactive noVNC on a random loopback port")
    try:
        options = parser.parse_args()
        run(build(), options)
    except (KeyboardInterrupt, EOFError):
        pass
    except (OSError, sp.CalledProcessError) as error:
        sys.exit(str(error))
    except queue.Empty:
        sys.exit("Timed out waiting for Flutter")
