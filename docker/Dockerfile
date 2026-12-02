# The environment nphp's tests run in, locally and in CI: the reference
# PHP, the Rust toolchain and the tools the test harness needs, all at
# pinned versions, so a test gives the same result on every machine.
#
# Use it through tools/run_in_docker.sh (see dev-docs/05-test-harness.md).
# Changing this file changes the image tag, so every machine rebuilds it.

# The official PHP image, pinned by digest. PHP 8.5 is the reference
# (dev-docs/00-overview.md); bump the version and the digest together.
FROM php:8.5.13-cli-trixie@sha256:e33c9c494e41d56e18c4e9609b98dbdeac68682916cd7d2917582492a6e15618

# The Rust that builds and lints nphp (clippy's lints change between
# releases). Keep it at or above rust-version in Cargo.toml.
ARG RUST_VERSION=1.100.1

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        build-essential ca-certificates curl file git locales pkg-config python3 unzip \
    && rm -rf /var/lib/apt/lists/*

# The one locale besides C that php-src's tests look for and that the
# GitHub runner has: en_US.UTF-8 (setlocale() tests skip without it).
RUN sed -i 's/^# *en_US.UTF-8 UTF-8/en_US.UTF-8 UTF-8/' /etc/locale.gen \
    && locale-gen \
    && locale -a | grep -qx 'en_US.utf8'

ENV RUSTUP_HOME=/usr/local/rustup \
    PATH=/usr/local/cargo/bin:$PATH
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
        | CARGO_HOME=/usr/local/cargo sh -s -- -y --no-modify-path --profile minimal \
            --default-toolchain "$RUST_VERSION" --component rustfmt,clippy \
    && chmod -R a+rX "$RUSTUP_HOME" /usr/local/cargo \
    && rustc --version && php --version

# Composer, for the Laravel corpus (composer create-project).
COPY --from=composer:2.11.3 /usr/bin/composer /usr/local/bin/composer

# tools/run_in_docker.sh runs commands as the calling user, with a home and
# a Cargo cache under target/docker in the checkout.
ENV HOME=/tmp \
    NPHP_REQUIRE_PHP=1
