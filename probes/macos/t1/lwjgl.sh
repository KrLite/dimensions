#!/bin/sh
# Opt-in Apple Silicon probe only. Same six LWJGL artifacts as Java Edition 1.21.11.
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
mkdir -p "$ROOT/build/lwjgl"
cd "$ROOT/build/lwjgl"
fetch() {
  file="$1-3.3.3$2.jar"
  if [ ! -f "$file" ]; then
    curl --proto '=https' --fail --silent --show-error --max-time 60 \
      "https://libraries.minecraft.net/org/lwjgl/$1/3.3.3/$file" -o "$file.part"
    printf '%s  %s\n' "$3" "$file.part" | shasum -a 256 -c -
    mv "$file.part" "$file"
  else
    printf '%s  %s\n' "$3" "$file" | shasum -a 256 -c -
  fi
}
fetch lwjgl '' dc9c7b2d48e8396d68895f8902ffa01e46253de44dfe927533ff09457ebfeec4
fetch lwjgl -natives-macos-arm64 50ac9ca09e59f051dcacf4dc0b2145e9e916e6ab14633b75694231bfe59314a8
fetch lwjgl-glfw '' bedc757fd2b1b255146db26b74b9cbd1fcf5644b89b47b104fa721c741604259
fetch lwjgl-glfw -natives-macos-arm64 b9451d67bc17c906fb8282a5522f258b022f30569e0b62da001d590a17b45e19
fetch lwjgl-opengl '' 5062da750e5f7ec89e27e8b67b7d40fa8c4b16890159e35f828116ce6c8eca1e
fetch lwjgl-opengl -natives-macos-arm64 f1b3f1de83f973abae3a4bc32db5b229ae5d55cc80dbbc5f7c841812fe20b5fe
