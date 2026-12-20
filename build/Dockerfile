# Environnement de construction de nasbyoni (Debian 13 + live-build + Rust + Node.js)
FROM debian:trixie

ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      live-build debootstrap squashfs-tools xorriso grub-pc-bin grub-efi-amd64-bin mtools dosfstools \
      curl ca-certificates git build-essential pkg-config nodejs npm cpio zstd \
    && rm -rf /var/lib/apt/lists/*

# Rust récent via rustup
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo PATH=/opt/cargo/bin:$PATH
RUN curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable

WORKDIR /src
ENTRYPOINT ["/bin/bash", "/src/build/build-iso.sh"]
