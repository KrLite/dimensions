#!/bin/bash
set -euo pipefail

if [[ ${1:-} == preview ]]; then
  x11vnc -display "$DISPLAY" -localhost -rfbport 5900 -nopw -forever -shared -noremote \
    -nosel -quiet >&2 &
  websockify --web=/usr/share/novnc 6080 localhost:5900 >&2 &
fi

exec flutter run -d linux --debug --no-pub --machine --dart-define=DIMENSIONS_PREVIEW=true \
  --use-application-binary=build/linux/arm64/debug/bundle/dimensions
