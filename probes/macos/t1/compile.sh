#!/bin/sh
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
BUILD="$ROOT/build"
rm -rf "$BUILD/classes"
mkdir -p "$BUILD/classes"

JAVAC=${JAVAC:-javac}
"$JAVAC" -encoding UTF-8 -d "$BUILD/classes" "$ROOT/src/java/kr/dimensions/t1/WorkspacePeer.java" "$ROOT/src/java/T1Game.java"
if [ "${1:-}" = --glfw ]; then
  sh "$ROOT/lwjgl.sh"
  "$JAVAC" -encoding UTF-8 -cp "$BUILD/classes:$BUILD/lwjgl/*" -d "$BUILD/classes" "$ROOT"/src/glfw/*.java
fi
JDK=${JAVA_HOME:-$(/usr/libexec/java_home)}
xcrun clang -dynamiclib -fobjc-arc -Wall -Wextra -Werror -Wno-unused-parameter -mmacosx-version-min=13.0 \
  -I"$JDK/include" -I"$JDK/include/darwin" -framework AppKit "$ROOT/src/native/Activation.m" -o "$BUILD/libT1Activation.dylib"
if [ "${1:-}" = --glfw ]; then
  xcrun clang -dynamiclib -fobjc-arc -Wall -Wextra -Werror -Wno-unused-parameter -mmacosx-version-min=13.0 \
    -I"$JDK/include" -I"$JDK/include/darwin" -framework AppKit -framework QuartzCore -framework CoreGraphics \
    "$ROOT/src/native/GlfwLayers.m" -o "$BUILD/libGlfwLayers.dylib"
fi
xcrun swiftc -O -framework AppKit "$ROOT/src/swift/ProtocolHost.swift" "$ROOT/src/swift/main.swift" -o "$BUILD/t1-host"
printf 'Built %s and real JVM classes in %s\n' "$BUILD/t1-host" "$BUILD/classes"
