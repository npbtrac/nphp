# nphp_libjpeg_sys

libjpeg-turbo 3.2.1, the release archive
https://github.com/libjpeg-turbo/libjpeg-turbo/releases/download/3.2.1/libjpeg-turbo-3.2.1.tar.gz
(SHA-256 `c27ad72a68da151177929aa969ae773a2da5ac2af9ce946079314fdac8cece7f`,
the digest GitHub publishes for the release asset; its signature
`libjpeg-turbo-3.2.1.tar.gz.sig` checks with the libjpeg-turbo project's
signing key `0338 C8D8 D9FD A62C F9C4 21BD 7EC2 DBB6 F4DB F434`), built
statically by `build.rs` for the gd extension.

`libjpeg/src/` holds the files of the release's `src/` that the libjpeg
API library (`jpeg-static`) compiles with CMake's default options on
Linux, and the headers they include, unchanged; `libjpeg/src/wrapper/`
holds the release's wrappers that compile a module once per data
precision; `libjpeg/simd/` holds only the SIMD headers the C files
include. `libjpeg/LICENSE.md` and `libjpeg/README.ijg` are the release's
licence files. `libjpeg/generated/` holds what CMake would generate:
`jconfig.h` and `jconfigint.h`, written by hand for Linux (glibc and musl),
and `jversion.h`, made from `src/jversion.h.in`.

The SIMD extensions are left out: on x86-64 they are assembly that needs
nasm. JPEG encoding and decoding are therefore slower than with a system
libjpeg-turbo built with them (see dev-docs/08-standard-library.md for a
measurement), but give the same bytes and pixels: libjpeg-turbo's SIMD
code computes exactly what its C code does for the default (`JDCT_ISLOW`)
DCT and the colour conversions gd uses.

To update libjpeg-turbo, replace `libjpeg/src/`, `libjpeg/src/wrapper/` and
`libjpeg/simd/*.h` with the same files of a newer release (the
`JPEG_SOURCES` of its `CMakeLists.txt`), compare `jconfig.h.in` and
`jconfigint.h.in` with the hand-written files, and change the version
here, in `Cargo.toml`, in `src/lib.rs` and in `generated/`.
