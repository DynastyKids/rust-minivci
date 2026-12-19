# Build image for the Jenkins Linux stage: Rust + MinGW + ARM/i686 cross GCC.
FROM ubuntu:24.04
ENV DEBIAN_FRONTEND=noninteractive \
    RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:$PATH
RUN apt-get update && apt-get install -y --no-install-recommends \
        ca-certificates curl build-essential pkg-config zip git \
        mingw-w64 gcc-aarch64-linux-gnu gcc-arm-linux-gnueabihf gcc-i686-linux-gnu \
    && rm -rf /var/lib/apt/lists/*
RUN curl -sSfo /tmp/rustup-init https://static.rust-lang.org/rustup/dist/$(uname -m)-unknown-linux-gnu/rustup-init \
    && chmod +x /tmp/rustup-init && /tmp/rustup-init -y --profile minimal --default-toolchain stable \
        --component clippy \
        --target i686-pc-windows-gnu --target x86_64-pc-windows-gnu \
        --target i686-unknown-linux-gnu --target aarch64-unknown-linux-gnu \
        --target armv7-unknown-linux-gnueabihf \
    && rm /tmp/rustup-init && chmod -R a+rwX /usr/local/cargo /usr/local/rustup
