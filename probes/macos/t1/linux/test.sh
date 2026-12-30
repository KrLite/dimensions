#!/bin/bash
# Run after fabric:remapJar and minecraft/package.sh --local. Optional argument: empty evidence directory.
set -euo pipefail
cd "$(dirname "$0")"
res="$PWD/../build/Dimensions T1 Minecraft Local.app/Contents/Resources"
mod="$PWD/../fabric/build/libs/dimensions-t1-navigation-1.0.0.jar"
[[ -f $mod && -f $res/classpath.txt ]] || { echo 'Build the local T1 package and Fabric remapJar first.' >&2; exit 1; }
[[ $(docker info --format '{{.Architecture}}') == aarch64 ]] || { echo 'Requires Linux ARM64 Docker' >&2; exit 1; }
work=$(mktemp -d)
name="t1-linux-${work##*.}"
name=$(echo "$name" | tr '[:upper:]' '[:lower:]')
cleanup() {
    docker rm -f "$name" >/dev/null 2>&1 || true
    docker image rm "$name" >/dev/null 2>&1 || true
    rm -rf "$work"
}
trap cleanup EXIT
mkdir "$work/mods"
cp "$res"/mods/fabric-*.jar "$mod" "$work/mods/"
grep -v 'natives-macos' "$res/classpath.txt" | sed 's|^|/mc/|' | paste -sd: - > "$work/cp"
while read -r hash module; do
    file="$module-3.3.3-natives-linux-arm64.jar"
    curl --max-time 45 -fsS "https://repo.maven.apache.org/maven2/org/lwjgl/$module/3.3.3/$file" -o "$work/$file"
    echo "$hash  $work/$file" | shasum -a 256 -c -s -
done < natives.sha256
# Empty build context: client JARs, assets and test captures never enter image layers.
docker build -q -t "$name" - < Dockerfile
result=0
docker run --name "$name" --network none --init -v "$PWD:/test:ro" -v "$work:/deps:ro" \
    -v "$res/assets:/mc/assets:ro" -v "$res/libraries:/mc/libraries:ro" -v "$res/versions:/mc/versions:ro" \
    "$name" sh -ec 'gcc -Wall -Werror -include jni.h -I/include -I/include/linux -shared -fPIC /test/activation.c -o x.so -lX11
    cp -R /deps/mods .; mkdir evidence; printf "onboardAccessibility:false\nguiScale:2\n" >options.txt
    exec timeout 200 xvfb-run -a -s "-screen 0 960x640x24 -nolisten tcp" python3 -u /test/check.py' || result=$?
if [[ -n ${1:-} ]]; then
    mkdir "$1"
    docker cp "$name:/game/evidence/." "$1"
fi
exit "$result"
