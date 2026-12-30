FROM ubuntu:24.04

# Fetch in parallel on high-latency links. APT still resolves and checks each package.
RUN --mount=type=cache,target=/var/cache/apt/archives,sharing=locked \
    set -e; set -- --no-install-recommends \
    ca-certificates curl unzip xz-utils clang gcc cmake ninja-build pkg-config libstdc++-13-dev \
    libgtk-3-dev liblzma-dev libdbus-1-dev libsecret-1-dev libx11-dev openjdk-17-jdk-headless \
    libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev gstreamer1.0-plugins-base \
    gstreamer1.0-plugins-good libgl1-mesa-dri fonts-dejavu-core gsettings-desktop-schemas \
    dbus-x11 xvfb xauth xdotool imagemagick x11vnc novnc websockify rsync; \
    apt-get update; cd /var/cache/apt/archives; chown _apt .; \
    apt-get --print-uris -y install "$@" | sed -n "s/^'[^']*' \\([^_]*\\)_.*/\\1/p" | \
      xargs -P 12 -n 4 apt-get -qq download || echo 'APT will fetch missing packages during installation.'; \
    DEBIAN_FRONTEND=noninteractive apt-get -o Acquire::Retries=3 install -y "$@"; rm -rf /var/lib/apt/lists/*

USER ubuntu
ENV HOME=/home/ubuntu FLUTTER_ROOT=/home/ubuntu/flutter \
    PATH=/home/ubuntu/flutter/bin:/home/ubuntu/flutter/bin/cache/dart-sdk/bin:/home/ubuntu/.cargo/bin:$PATH \
    FLUTTER_SUPPRESS_ANALYTICS=true DART_SUPPRESS_ANALYTICS=true CI=true
WORKDIR /home/ubuntu
ARG RUST_VERSION
ENV RUSTUP_TOOLCHAIN=$RUST_VERSION
RUN curl -fsSLo rustup-init https://static.rust-lang.org/rustup/dist/aarch64-unknown-linux-gnu/rustup-init && \
    chmod +x rustup-init && ./rustup-init -y --profile minimal --default-toolchain "$RUST_VERSION" --no-modify-path && \
    rm rustup-init

# Flutter's Linux release archive is x64. Use the SDK's own engine pin to
# install ARM64 Dart, then build the CLI without invoking the checkout updater.
COPY --chown=ubuntu:ubuntu flutter/bin/ flutter/bin/
RUN flutter/bin/internal/update_dart_sdk.sh
COPY --chown=ubuntu:ubuntu flutter/packages/ flutter/packages/
RUN cd flutter/packages/flutter_tools && dart pub get --enforce-lockfile && \
    dart --snapshot=../../bin/cache/flutter_tools.snapshot --snapshot-kind=app-jit \
      --packages=.dart_tool/package_config.json --no-enable-mirrors bin/flutter_tools.dart --no-version-check >/dev/null && \
    printf '%s\n' '#!/bin/sh' 'exec dart "$FLUTTER_ROOT/bin/cache/flutter_tools.snapshot" --no-version-check "$@"' > ../../bin/flutter && \
    chmod +x ../../bin/flutter && flutter precache --linux

WORKDIR /home/ubuntu/dimensions/app
COPY --chown=ubuntu:ubuntu app/pubspec.* ./
COPY --chown=ubuntu:ubuntu app/linux/ linux/
RUN flutter pub get --enforce-lockfile
COPY --chown=ubuntu:ubuntu Cargo.* ../
COPY --chown=ubuntu:ubuntu crates/ ../crates/
COPY --chown=ubuntu:ubuntu app/rust/ rust/
COPY --chown=ubuntu:ubuntu app/tool/icons/ tool/icons/
RUN cargo fetch --locked --target aarch64-unknown-linux-gnu && \
    cargo fetch --locked --target aarch64-unknown-linux-gnu --manifest-path tool/icons/Cargo.toml
# The native-assets hook selects Cargo's release profile even for Flutter debug.
ENV CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=3 CARGO_PROFILE_RELEASE_OPT_LEVEL=0 \
    CARGO_PROFILE_RELEASE_DEBUG=1 CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true \
    CARGO_TARGET_DIR=/home/ubuntu/target
COPY --chown=ubuntu:ubuntu app/assets/instance_icons.txt assets/
RUN cargo build --locked --release --target aarch64-unknown-linux-gnu -p dimensions_bridge
COPY --chown=ubuntu:ubuntu app/ ./
RUN flutter build linux --debug --no-pub --dart-define=DIMENSIONS_PREVIEW=true

ENV DISPLAY=:99 GDK_BACKEND=x11 LIBGL_ALWAYS_SOFTWARE=1 GSETTINGS_BACKEND=memory
ENV XAUTHORITY=/home/ubuntu/.Xauthority
ENTRYPOINT ["xvfb-run", "-f", "/home/ubuntu/.Xauthority", "-s", "-screen 0 1280x720x24 -nolisten tcp", "dbus-run-session", "--", "bash", "tool/linux/session.sh"]
