#!/bin/sh
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
"$ROOT/compile.sh"
BUILD="$ROOT/build"
APP="$BUILD/DimensionsT1Probe.app"
RUNTIME="$APP/Contents/Resources/runtime"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/classes"
cp "$BUILD/t1-host" "$APP/Contents/MacOS/T1Host"
cp "$BUILD/libT1Activation.dylib" "$APP/Contents/Resources/"
cp -R "$BUILD/classes/." "$APP/Contents/Resources/classes/"
JLINK=${JLINK:-jlink}
"$JLINK" --add-modules java.base,java.desktop --strip-debug --no-header-files --no-man-pages --output "$RUNTIME"
cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>T1Host</string>
<key>CFBundleIdentifier</key><string>kr.dimensions.t1-probe</string>
<key>CFBundleName</key><string>Dimensions T1 Probe</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>1.0</string>
<key>LSMinimumSystemVersion</key><string>13.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
printf 'Packaged self-contained JVM probe: %s\n' "$APP"
