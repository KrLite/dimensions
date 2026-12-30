#!/bin/bash
# After fabric:remapJar, build with --dart-define=DIMENSIONS_GAME_NAVIGATION=true.
# This packages the experimental capability; each instance still opts in separately.
set -euo pipefail
out="${TARGET_BUILD_DIR:?}/${UNLOCALIZED_RESOURCES_FOLDER_PATH:?}/DimensionsNavigation"
# Xcode can reuse a previously opted-in product for a normal build.
rm -rf "$out"
IFS=, read -ra definitions <<< "${DART_DEFINES:-}"
for encoded in "${definitions[@]:-}"; do
    case "$(printf '%s' "$encoded" | base64 -D)" in
        DIMENSIONS_GAME_NAVIGATION=true)
            root="$PROJECT_DIR/../../probes/macos/t1"
            "$root/fabric/stage.sh" "$out/mods"
            jdk=$(/usr/libexec/java_home -v 21)
            xcrun clang -dynamiclib -fobjc-arc -Wall -Wextra -Werror -Wno-unused-parameter \
                -mmacosx-version-min=14.0 -arch arm64 -arch x86_64 \
                -I"$jdk/include" -I"$jdk/include/darwin" -framework AppKit \
                "$root/src/native/Activation.m" -o "$out/libT1Activation.dylib"
            codesign --force --sign "${EXPANDED_CODE_SIGN_IDENTITY:--}" "$out/libT1Activation.dylib"
            break ;;
    esac
done
