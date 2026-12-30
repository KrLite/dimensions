#!/bin/bash
# Local only: never distribute the resulting app, which contains the client and assets.
set -euo pipefail
umask 077
SRC=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$SRC/.." && pwd)
REPO=$(cd "$ROOT/../../.." && pwd)
CORE="$REPO/crates/dimensions-core"
CACHE=$(cd "${1:?Supply an isolated verified runtime cache}" && pwd)
GRADLE=${GRADLE_USER_HOME:-$HOME/.gradle}
export JAVA_HOME=${JAVA_HOME:-$(/usr/libexec/java_home -v 21)}
export PATH="$JAVA_HOME/bin:$PATH"
BUILD="$ROOT/build"
mkdir -p "$BUILD"
WORK=$(mktemp -d "$BUILD/entry.XXXXXXXX")
trap 'rm -rf "$WORK"' EXIT
NAME='Dimensions T1 Minecraft'
ID=kr.dimensions.t1.minecraft
FLAGS=(-D T1_MINECRAFT)
case "${2:-}" in
    --local) NAME="$NAME Local"; ID="$ID.local"; FLAGS+=(-D T1_LOCAL) ;;
    '') ;;
    *) echo 'Expected --local or no second argument' >&2; exit 2 ;;
esac
APP="$WORK/$NAME.app"
BIN="$APP/Contents/MacOS"
RES="$APP/Contents/Resources"
mkdir -p "$BIN" "$RES"/{classes,mods,assets/indexes} "$WORK/auth/microsoft"

if [[ ${2:-} == --local ]]; then
    cp "$REPO/Cargo.lock" "$SRC/local.rs" "$WORK/auth/"
    cat > "$WORK/auth/Cargo.toml" <<TOML
[package]
name = "t1-local"
version = "0.1.0"
edition = "2024"
[workspace]
[lib]
crate-type = ["staticlib"]
path = "local.rs"
[dependencies]
dimensions-core = { path = "$CORE" }
TOML
    export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$BUILD/auth-target}
    (cd "$WORK/auth" && cargo test --offline --quiet && cargo build --locked --offline --quiet)
    AUTH="$CARGO_TARGET_DIR/debug/libt1_local.a"
else
    # Compile exactly the existing OAuth and ownership checks, without the account store.
    cp "$SRC/Cargo.toml.in" "$WORK/auth/Cargo.toml"
    cp "$REPO/Cargo.lock" "$SRC/sign_in.rs" "$CORE/src/microsoft.rs" "$WORK/auth/"
    cp "$CORE/src/microsoft/"{diagnostics,http_tests}.rs "$WORK/auth/microsoft/"
    export CARGO_TARGET_DIR="$BUILD/auth-target"
    (cd "$WORK/auth" && cargo test --offline --quiet && cargo build --locked --offline --quiet)
    AUTH="$CARGO_TARGET_DIR/debug/libt1_sign_in.a"
fi
"$ROOT/compile.sh"
cp "$BUILD/libT1Activation.dylib" "$RES/"
xcrun swiftc -O "${FLAGS[@]}" -import-objc-header "$SRC/SignIn.h" -framework AppKit -framework Security \
    -framework SystemConfiguration "$ROOT/src/swift/ProtocolHost.swift" "$SRC/Minecraft.swift" \
    "$ROOT/src/swift/main.swift" "$AUTH" -o "$BIN/T1Host"
javac --release 21 -d "$RES/classes" "$CORE/java/AuthenticatedLaunch.java" "$SRC/MinecraftBootstrap.java"

# Pin the complete ordered 1.21.11 macOS arm64 / Loader 0.20.1 classpath, not arbitrary cache contents.
jq -er '.fabricClasspath[]' "$CACHE/../verified-plan.json" > "$RES/classpath.txt"
cd "$RES"
echo 'c3e1a3faeee06d0168589dfa35fac6bb1d36af831f9d8fa2b5051532106cf513  classpath.txt' | shasum -a 256 -c -
while IFS= read -r entry; do
    mkdir -p "$(dirname "$entry")"
    cp -c "$CACHE/$entry" "$entry"
    shasum -a 256 "$entry" | cut -c1-64
done < classpath.txt > "$WORK/digests"
echo "d97648001b7cad2c378ea1dbdc997bd6c93f56ad1eee3191d489cae2b2e07026  $WORK/digests" | shasum -a 256 -c -
cp "$CACHE/assets/indexes/29.json" assets/indexes/
echo 'c8a5b39971f33e9bbaa23b69fa1c4f408e2722eb72cfe6f6108f98b14c475cf8  assets/indexes/29.json' | shasum -a 256 -c -
cp -cR "$CACHE/assets/objects" assets/
if [[ -n $(find assets -type l -print -quit) ]]; then echo 'Unexpected linked asset' >&2; exit 1; fi
jq -r '.objects[].hash | "\(.)  assets/objects/\(.[0:2])/\(.)"' assets/indexes/29.json | shasum -c -s -
api() {
    local module=$1 version=$2 hash=$3
    local jar="$module-$version.jar"
    cp "$GRADLE/caches/modules-2/files-2.1/net.fabricmc.fabric-api/$module/$version/$hash/$jar" mods/
    echo "$hash  mods/$jar" | shasum -c -
}
api fabric-api-base 1.0.5+4ebb5c083e 555b845e5ea7141b01bef15460980659d94f16f7
api fabric-lifecycle-events-v1 2.6.15+4ebb5c083e 40e1f2b9098d25b11eeca625289119f8864ed2b3
api fabric-screen-api-v1 3.1.7+4ebb5c083e 955e25069d767cc5e3030dd564001cd50ef6c37c
api fabric-resource-loader-v1 1.0.11+41ac47f03e b06e544d44b73fb3797fe315f8cf4e54e1abff99
cp "$ROOT/fabric/build/libs/dimensions-t1-navigation-1.0.0.jar" mods/
jlink --add-modules java.se,jdk.unsupported,jdk.crypto.ec,jdk.management,jdk.naming.dns,jdk.zipfs,jdk.net,jdk.jfr,jdk.security.auth \
    --strip-debug --no-header-files --no-man-pages --output "$RES/runtime"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>T1Host</string>
<key>CFBundleIdentifier</key><string>$ID</string>
<key>CFBundleName</key><string>$NAME</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>LSMinimumSystemVersion</key><string>14.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
"$BIN/T1Host" --preflight
cd "$BUILD"
if [[ -d "${APP##*/}" ]]; then mv "${APP##*/}" "$WORK/previous.app"; fi
mv "$APP" .
printf 'Local app: %s/%s\n' "$BUILD" "${APP##*/}"
