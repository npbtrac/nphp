# libpq of PostgreSQL 18.6

These are files of the PostgreSQL 18.6 release, the libpq PHP's
`pdo_pgsql` links on Ubuntu 26.04 (`PostgreSQL(libpq) Version => 18.6`):

- source: <https://ftp.postgresql.org/pub/source/v18.6/postgresql-18.6.tar.bz2>
- size: 22,632,314 bytes
- SHA-256 (as published next to it, in
  <https://ftp.postgresql.org/pub/source/v18.6/postgresql-18.6.tar.bz2.sha256>):
  `555610c24d53e4316da5b7d3fc25c279d96856d5e0e23ee308c328c5fa881d9f`

Only what a static libpq with TLS on OpenSSL (`--with-ssl=openssl`)
links is kept, in the release's own layout:

- `src/interfaces/libpq/`: the `.c` files of `libpq.a` (without
  `legacy-pqsignal.c`, the pre-9.3 `pqsignal()` nothing calls), with
  `fe-secure-common.c` and `fe-secure-openssl.c`, and the headers they
  include;
- `src/common/` and `src/port/`: the files of `libpgcommon_shlib.a` and
  `libpgport_shlib.a` the linker pulls into `libpq.so` (found with a
  linker map of a configured build), with `strlcpy.c`, `strlcat.c` and
  `explicit_bzero.c` for C libraries without them; with OpenSSL, the
  hashes and HMAC are `cryptohash_openssl.c` and `hmac_openssl.c` (on
  libcrypto) instead of `cryptohash.c`, `hmac.c`, `md5.c`, `sha1.c` and
  `sha2.c`;
- `src/include/`: the headers those files include (`gcc -MM`), and
  `port/linux.h` and `port/darwin.h`;
- `COPYRIGHT`: the PostgreSQL Licence the files are under.

One line is changed: `src/include/pg_config_manual.h` sets
`DEFAULT_PGSOCKET_DIR` to `/var/run/postgresql` instead of `/tmp`, as
Debian's and Ubuntu's libpq do, so a data source name without a host finds
the same server as PHP does there.

The files configure and make would generate (`pg_config.h`,
`pg_config_os.h`, `pg_config_paths.h`) are nphp's own, in `../include/`,
with `nphp_libpq_rename.h`, which gives every global symbol an `nphp_`
prefix (`PQfreeNotify`, which `libpq-fe.h` hides behind a macro, keeps its
name).

To update, download a newer 18.x release, check it against its `.sha256`
file, copy the same files again, apply the `pg_config_manual.h` change,
compare `../include/pg_config.h` with what the release's configure writes
(with the options listed at its top), and make the rename list again:
compile the files as `../build.rs` does, then
`nm -g --defined-only *.o`. Change the version here, in `../Cargo.toml`,
`../include/pg_config.h` and `../src/lib.rs`.
