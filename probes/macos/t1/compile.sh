#!/bin/sh
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
BUILD="$ROOT/build"
rm -rf "$BUILD/classes"
mkdir -p "$BUILD/classes"

JAVAC=${JAVAC:-javac}
"$JAVAC" -encoding UTF-8 -d "$BUILD/classes" "$ROOT/src/java/T1Game.java"
xcrun swiftc -O -framework AppKit "$ROOT/src/swift/ProtocolHost.swift" "$ROOT/src/swift/main.swift" -o "$BUILD/t1-host"
printf 'Built %s and real JVM classes in %s\n' "$BUILD/t1-host" "$BUILD/classes"
