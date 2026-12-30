#!/bin/sh
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
"$ROOT/compile.sh" "$@"
JAVA=${JAVA:-$(command -v java)}
if [ "${1:-}" = --glfw ]; then
  "${JAVAC:-javac}" -cp "$ROOT/build/classes" -d "$ROOT/build/classes" "$ROOT/tests/InputTest.java"
  "$JAVA" -cp "$ROOT/build/classes" InputTest
fi
exec "$ROOT/build/t1-host" --headless-regression --java "$JAVA" --classes "$ROOT/build/classes"
