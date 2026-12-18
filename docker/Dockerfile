# The comparison image (epic 12, #79, story 2): everything needed to time
# nphp against PHP 8.5.13, and to serve comparison/script-web.php behind
# Apache and nginx next to PHP-FPM, at pinned versions, so a later run
# compares the same things. See dev-docs/01-comparison-image.md.
#
# Every version is pinned: the PHP images by digest, rustup by version
# and checksum, Rust by version, and Apache, nginx and the build
# tools by version, from a dated snapshot of Debian trixie
# (snapshot.debian.org keeps every snapshot, so the versions stay
# installable). Change one in a commit of its own, and measure again.

# PHP-FPM 8.5.13, PHP's reference behind nginx and Apache for script-web.php
# (crates/nphp/tests/web_server_comparison_test.rs): only its php-fpm
# program is taken, below. The official fpm image is built from the same
# PHP source, on the same Debian, as the CLI image.
FROM php:8.5.13-fpm-trixie@sha256:d553ecd923f2c205b416b0823015d9dc1553ac6f45cc9eda534eccb5fa7fd1d9 AS php-fpm-image

# PHP 8.5.13, the reference. Run it as `php -n`: no php.ini, so no
# OPcache and no JIT (the image loads neither without one either).
FROM php:8.5.13-cli-trixie@sha256:e33c9c494e41d56e18c4e9609b98dbdeac68682916cd7d2917582492a6e15618

# Run it as `php-fpm -n` too, with a configuration given by `-y`.
COPY --from=php-fpm-image /usr/local/sbin/php-fpm /usr/local/sbin/php-fpm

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

# Rust, to build nphp: the version of rust-toolchain.toml.
ARG RUSTUP_VERSION=1.29.3
ARG RUSTUP_SHA256=b1c8cb14e30889e7e2999e6b69e62d9e9b9ffc0f4df8180564d306d9680e6c55
ARG RUST_VERSION=1.99.1
ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:${PATH}
RUN curl -fsSL -o /tmp/rustup-init \
        "https://static.rust-lang.org/rustup/archive/${RUSTUP_VERSION}/x86_64-unknown-linux-gnu/rustup-init" \
    && echo "${RUSTUP_SHA256}  /tmp/rustup-init" | sha256sum -c - \
    && chmod +x /tmp/rustup-init \
    && /tmp/rustup-init -y --no-modify-path --profile minimal \
        --default-toolchain "${RUST_VERSION}" --component rustfmt,clippy \
    && rm /tmp/rustup-init \
    && chmod -R a+w "${RUSTUP_HOME}" "${CARGO_HOME}"

WORKDIR /work
