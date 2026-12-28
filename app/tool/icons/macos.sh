#!/bin/sh
set -eu
export PATH="$PATH:${CARGO_HOME:-$HOME/.cargo}/bin"
tool="$PROJECT_DIR/../tool/icons"
out="$PROJECT_TEMP_DIR/DimensionsIcons"
catalog="$PROJECT_DIR/Runner/Assets.xcassets/AppIcon.appiconset"

# The aggregate target runs before actool. A clean checkout contains only the
# catalog metadata; regenerate if the checkout or derived data was cleaned.
if [ -f "$out/complete" ]; then
  current=yes
  for file in "$tool"/Cargo.* "$tool"/Dimensions.svg "$tool"/blocks/*.png "$tool"/src/main.rs "$0"; do
    if [ "$file" -nt "$out/complete" ]; then current=no; break; fi
  done
  for size in 16 32 64 128 256 512 1024; do
    if [ ! -f "$catalog/app_icon_$size.png" ]; then current=no; break; fi
  done
  if [ "$current" = yes ]; then exit 0; fi
fi
cargo run --locked --manifest-path "$tool/Cargo.toml" --target-dir "$out/target" -- macos "$out"
cp "$out/AppIcon.appiconset/"*.png "$catalog/"
touch "$out/complete"
