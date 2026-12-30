#!/bin/sh
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
[ -d "$ROOT/build/DimensionsT1Probe.app" ] || "$ROOT/package.sh"
exec "$ROOT/build/DimensionsT1Probe.app/Contents/MacOS/T1Host"
