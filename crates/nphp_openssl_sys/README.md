# nphp_openssl_sys

OpenSSL 3.5.10 (the current 3.5 LTS release) from
<https://github.com/openssl/openssl/releases/download/openssl-3.5.10/openssl-3.5.10.tar.gz>
(SHA-256 `809c73022dfbda5dc7c6c6908cb838d59cbbace61c02f4e6b5cbf0b3c456ca03`,
the same on the GitHub release and on <https://www.openssl.org/source/>).

`openssl/` holds the release's `LICENSE.txt`, `Configure`, `config`,
`configdata.pm.in`, `VERSION.dat`, `build.info` and the folders the
library build reads: `Configurations/`, `crypto/`, `providers/`, `ssl/`,
`include/`, `util/`, `exporters/` and `external/perl/` (the command-line
tool, tests, fuzzers, demos and documentation are left out). One line is
changed: the top `build.info` lists only `SUBDIRS=crypto ssl util
providers`, since `apps/`, `tools/`, `fuzz/` and `doc/` aren't vendored.

`build.rs` runs OpenSSL's `Configure` (needs `perl`) and `make` in
`OUT_DIR` and links `libssl.a` and `libcrypto.a` (as
`libnphp_openssl_ssl.a` and `libnphp_openssl_crypto.a`, so no system
OpenSSL is picked up): libssl is the TLS client of libpq
(`nphp_libpq_sys`) and pdo_mysql. Its include paths are exported to
other build scripts as `DEP_NPHP_OPENSSL_INCLUDE`. `glue/` is a little C
that reaches OpenSSL structures for the extension. To update OpenSSL, replace
`openssl/` with the same files of a newer release, apply the `build.info`
change again, and update `OPENSSL_VERSION_NUMBER` and
`OPENSSL_VERSION_TEXT` in `src/lib.rs`.
