#!/bin/sh
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
"$ROOT/compile.sh"
JAVA=${JAVA:-$(command -v java)}
exec "$ROOT/build/t1-host" --headless-regression --java "$JAVA" --classes "$ROOT/build/classes"
