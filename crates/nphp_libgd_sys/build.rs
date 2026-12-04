//! Builds the copy of libgd that php-src bundles (`ext/gd/libgd` of PHP
//! 8.5.13) the way php-src's `config.m4` builds it with `--enable-gd
//! --with-jpeg --with-webp` and without FreeType, XPM and AVIF: the
//! `extra_sources` of `config.m4`, less `gd_avif.c`, `gdft.c`, `gdkanji.c`
//! and `gdxpm.c`, which only build code for those, with `HAVE_LIBPNG`,
//! `HAVE_LIBJPEG` and `HAVE_LIBWEBP`, on the bundled zlib, libpng,
//! libjpeg-turbo and libwebp (their headers come from the `DEP_*_INCLUDE`
//! of their -sys crates). `shim/` stands in for the PHP headers the copy
//! includes, and `glue/` holds nphp's C glue (see `src/lib.rs`).

use std::env;

/// The libgd files php-src's `config.m4` compiles, without those of
/// FreeType, XPM, AVIF and the JIS fonts.
const SOURCE_FILE_ITEMS: &[&str] = &[
    "gd_bmp.c",
    "gd_color_match.c",
    "gd_crop.c",
    "gd_filter.c",
    "gd_gd.c",
    "gd_gd2.c",
    "gd_gif_in.c",
    "gd_gif_out.c",
    "gd_interpolation.c",
    "gd_io_dp.c",
    "gd_io_file.c",
    "gd_io_ss.c",
    "gd_io.c",
    "gd_jpeg.c",
    "gd_matrix.c",
    "gd_png.c",
    "gd_rotate.c",
    "gd_security.c",
    "gd_ss.c",
    "gd_tga.c",
    "gd_topal.c",
    "gd_transform.c",
    "gd_wbmp.c",
    "gd_webp.c",
    "gd_xbm.c",
    "gd.c",
    "gdcache.c",
    "gdfontg.c",
    "gdfontl.c",
    "gdfontmb.c",
    "gdfonts.c",
    "gdfontt.c",
    "gdhelpers.c",
    "gdtables.c",
    "wbmp.c",
];

fn main() {
    let mut c_build = cc::Build::new();
    c_build.include("shim").include("libgd");
    for dependency_name in ["NPHP_ZLIB", "NPHP_LIBPNG", "NPHP_LIBJPEG"] {
        let include_list =
            env::var_os(format!("DEP_{dependency_name}_INCLUDE")).unwrap_or_default();
        for include_path in env::split_paths(&include_list) {
            c_build.include(include_path);
        }
    }
    let webp_include = env::var_os("DEP_NPHP_LIBWEBP_INCLUDE").unwrap_or_default();
    for include_path in env::split_paths(&webp_include) {
        // gd_webp.c includes "webp/decode.h", libwebp's own files
        // "src/webp/decode.h".
        c_build.include(include_path.join("src"));
        c_build.include(include_path);
    }
    c_build
        .define("HAVE_GD_BUNDLED", "1")
        .define("HAVE_LIBPNG", "1")
        .define("HAVE_GD_PNG", "1")
        .define("HAVE_LIBJPEG", "1")
        .define("HAVE_GD_JPG", "1")
        .define("HAVE_LIBWEBP", "1")
        .define("HAVE_GD_WEBP", "1")
        .warnings(false);
    for source_file in SOURCE_FILE_ITEMS {
        c_build.file(format!("libgd/{source_file}"));
    }
    c_build.file("glue/nphp_gd_glue.c");
    c_build.compile("nphp_libgd");
    println!("cargo:rerun-if-changed=libgd");
    println!("cargo:rerun-if-changed=shim");
    println!("cargo:rerun-if-changed=glue");
    println!("cargo:rerun-if-changed=build.rs");
}
