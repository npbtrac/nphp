# nphp_libzip_sys

libzip 1.12.1, the release archive
https://github.com/nih-at/libzip/releases/download/v1.12.1/libzip-1.12.1.tar.xz
(the same file as https://libzip.org/download/libzip-1.12.1.tar.xz, SHA-256
`c40062022a1963c80573d48f6070792297cecd7c6bffe3aefcac0d8b9bee8913`, the
digest GitHub publishes for the release asset), built statically by
`build.rs` on the bundled zlib (`nphp_zlib_sys`).

`libzip/lib/` holds the files of the release's `lib/` that a Linux build
without bzip2, xz, zstd and the AES crypto backends compiles (the
`ZIP_SOURCES` of `lib/CMakeLists.txt`, plus `zip_source_file_stdio_named.c`
and `zip_random_unix.c`) and the headers they include, unchanged;
`libzip/LICENSE` is the release's licence. `libzip/generated/` holds what
libzip's CMake build would generate: `config.h` and `zipconf.h`, written by
hand for Linux (glibc and musl), and `zip_err_str.c`, made by
`cmake/GenerateZipErrorStrings.cmake` from `zip.h` and `zipint.h`.

To update libzip, replace `libzip/lib/` with the same files of a newer
release, generate `zip_err_str.c` again (configure the release with CMake
and copy `lib/zip_err_str.c` from the build folder), compare
`config.h.in` and `zipconf.h.in` with the hand-written files, and change
the version here, in `Cargo.toml` and in `src/lib.rs`.
