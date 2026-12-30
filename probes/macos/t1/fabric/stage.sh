#!/bin/bash
# Stage only verified API modules and our remapped client, never the game itself.
set -euo pipefail
root=$(cd "$(dirname "$0")" && pwd)
mods=${1:?Expected a new destination for Fabric modules}
gradle=${GRADLE_USER_HOME:-$HOME/.gradle}
mkdir -p "$mods"
api() {
    local module=$1 version=$2 hash=$3
    local jar="$module-$version.jar"
    cp "$gradle/caches/modules-2/files-2.1/net.fabricmc.fabric-api/$module/$version/$hash/$jar" "$mods/"
    echo "$hash  $mods/$jar" | shasum -c -
}
api fabric-api-base 1.0.5+4ebb5c083e 555b845e5ea7141b01bef15460980659d94f16f7
api fabric-lifecycle-events-v1 2.6.15+4ebb5c083e 40e1f2b9098d25b11eeca625289119f8864ed2b3
api fabric-screen-api-v1 3.1.7+4ebb5c083e 955e25069d767cc5e3030dd564001cd50ef6c37c
api fabric-resource-loader-v1 1.0.11+41ac47f03e b06e544d44b73fb3797fe315f8cf4e54e1abff99
cp "$root/build/libs/dimensions-t1-navigation-1.0.0.jar" "$mods/"
