# The comparison image (epic 12, #79, story 2): everything needed to time
# nphp against PHP 8.5.13 and Go on Script 1, and to serve Script 2
# behind Apache and nginx, at pinned versions, so a later run compares the
# same things. See dev-docs/01-comparison-image.md.
#
# Every version is pinned: the PHP image by digest, Go and rustup by
# version and checksum, Rust by version, and Apache, nginx and the build
# tools by version, from a dated snapshot of Debian trixie
# (snapshot.debian.org keeps every snapshot, so the versions stay
# installable). Change one in a commit of its own, and measure again.

# PHP 8.5.13, the reference. Run it as `php -n`: no php.ini, so no
# OPcache and no JIT (the image loads neither without one either).
FROM php:8.5.13-cli-trixie@sha256:e33c9c494e41d56e18c4e9609b98dbdeac68682916cd7d2917582492a6e15618

SHELL ["/bin/bash", "-o", "pipefail", "-c"]

# Debian trixie as it was on this date.
ARG DEBIAN_SNAPSHOT=20261208T000000Z
ARG APACHE_VERSION=2.4.71-1~deb13u1
ARG NGINX_VERSION=1.26.3-3+deb13u10
ARG BUILD_ESSENTIAL_VERSION=12.12

RUN rm -f /etc/apt/sources.list.d/debian.sources /etc/apt/sources.list \
    && printf '%s\n' \
        'Types: deb' \
        "URIs: http://snapshot.debian.org/archive/debian/${DEBIAN_SNAPSHOT}" \
        'Suites: trixie trixie-updates' \
        'Components: main' \
        'Signed-By: /usr/share/keyrings/debian-archive-keyring.gpg' \
        'Check-Valid-Until: no' \
        > /etc/apt/sources.list.d/debian-snapshot.sources \
    && apt-get update \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        "apache2=${APACHE_VERSION}" \
        "nginx=${NGINX_VERSION}" \
        "build-essential=${BUILD_ESSENTIAL_VERSION}" \
    && rm -rf /var/lib/apt/lists/*

# Go, for the Go program Script 1 is compared with (built with plain
# `go build`).
ARG GO_VERSION=1.27.3
ARG GO_SHA256=65efbc80fdc1fa2cd2631cad5b481777a68e8725f34e89f50fc6ac714e379b40
RUN curl -fsSL -o /tmp/go.tar.gz "https://go.dev/dl/go${GO_VERSION}.linux-amd64.tar.gz" \
    && echo "${GO_SHA256}  /tmp/go.tar.gz" | sha256sum -c - \
    && tar -C /usr/local -xzf /tmp/go.tar.gz \
    && rm /tmp/go.tar.gz

# Rust, to build nphp: the version of rust-toolchain.toml.
ARG RUSTUP_VERSION=1.29.3
ARG RUSTUP_SHA256=b1c8cb14e30889e7e2999e6b69e62d9e9b9ffc0f4df8180564d306d9680e6c55
ARG RUST_VERSION=1.99.1
ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:/usr/local/go/bin:${PATH}
RUN curl -fsSL -o /tmp/rustup-init \
        "https://static.rust-lang.org/rustup/archive/${RUSTUP_VERSION}/x86_64-unknown-linux-gnu/rustup-init" \
    && echo "${RUSTUP_SHA256}  /tmp/rustup-init" | sha256sum -c - \
    && chmod +x /tmp/rustup-init \
    && /tmp/rustup-init -y --no-modify-path --profile minimal \
        --default-toolchain "${RUST_VERSION}" --component rustfmt,clippy \
    && rm /tmp/rustup-init \
    && chmod -R a+w "${RUSTUP_HOME}" "${CARGO_HOME}"

WORKDIR /work
