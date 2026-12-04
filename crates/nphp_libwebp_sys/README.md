# nphp_libwebp_sys

libwebp 1.6.0, the release archive
https://storage.googleapis.com/downloads.webmproject.org/releases/webp/libwebp-1.6.0.tar.gz
(SHA-256 `e4ab7009bf0629fd11982d4c2aa83964cf244cffba7347ecd39019a9e38c4564`;
its signature `libwebp-1.6.0.tar.gz.asc` checks with the WebP release
signing key `6B0E 6B70 976D E303 EDF2 F601 F9C3 D6BD B823 2B5D`), built
statically by `build.rs` for the gd extension.

`libwebp/src/` holds the release's `src/dec`, `src/enc`, `src/dsp`,
`src/utils` and the public headers of `src/webp` that they include,
unchanged; `libwebp/sharpyuv/` holds the release's `sharpyuv` library,
which the encoder uses. `libwebp/COPYING`, `libwebp/PATENTS` and
`libwebp/AUTHORS` are the release's licence files. The demux and mux
libraries, the examples and the image I/O helpers are not vendored: gd
uses only `WebPGetInfo()`, `WebPDecodeARGB()`, `WebPEncodeRGBA()` and
`WebPEncodeLosslessRGBA()`.

To update libwebp, replace these folders with the same ones of a newer
release and change the version here, in `Cargo.toml` and in `src/lib.rs`.
