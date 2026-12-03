//! Builds timelib the way php-src's `ext/date/config0.m4` builds its
//! bundled copy (`HAVE_TIMELIB_CONFIG_H` with a `timelib_config.h`,
//! `-fwrapv`, `-Wno-implicit-fallthrough`), plus nphp's small C API over
//! it (`shim/nphp_date_shim.c`).

/// php-src's `timelib_sources` (`ext/date/config0.m4`), in its order.
const SOURCE_FILE_ITEMS: &[&str] = &[
    "astro.c",
    "dow.c",
    "parse_date.c",
    "parse_tz.c",
    "parse_posix.c",
    "timelib.c",
    "tm2unixtime.c",
    "unixtime2tm.c",
    "parse_iso_intervals.c",
    "interval.c",
];

fn main() {
    let mut c_build = cc::Build::new();
    c_build
        .include("include")
        .include("timelib")
        .define("HAVE_TIMELIB_CONFIG_H", "1")
        .warnings(false)
        .flag_if_supported("-fwrapv")
        .flag_if_supported("-Wno-implicit-fallthrough");
    for source_file in SOURCE_FILE_ITEMS {
        c_build.file(format!("timelib/{source_file}"));
    }
    c_build.file("shim/nphp_date_shim.c");
    c_build.compile("nphp_timelib");
    println!("cargo:rerun-if-changed=timelib");
    println!("cargo:rerun-if-changed=include");
    println!("cargo:rerun-if-changed=shim");
}
