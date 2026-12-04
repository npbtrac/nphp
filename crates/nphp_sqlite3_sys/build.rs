//! Builds the SQLite amalgamation (`sqlite3/sqlite3.c`) as a static
//! library, with the compile-time options of the SQLite that PHP 8.5's
//! `pdo_sqlite` links against on Debian and Ubuntu (`PRAGMA
//! compile_options` there), apart from the ones the amalgamation can't
//! take (`ENABLE_UPDATE_DELETE_LIMIT` needs a rebuilt parser) and loading
//! extensions from shared libraries, which a static nphp can't do.

use std::env;
use std::path::PathBuf;

/// The `-DSQLITE_...` options, as Debian builds its `libsqlite3`.
const COMPILE_OPTION_ITEMS: &[(&str, Option<&str>)] = &[
    ("SQLITE_ALLOW_ROWID_IN_VIEW", None),
    ("SQLITE_DEFAULT_AUTOVACUUM", Some("0")),
    ("SQLITE_DEFAULT_RECURSIVE_TRIGGERS", Some("1")),
    ("SQLITE_DIRECT_OVERFLOW_READ", None),
    ("SQLITE_ENABLE_COLUMN_METADATA", None),
    ("SQLITE_ENABLE_DBPAGE_VTAB", None),
    ("SQLITE_ENABLE_DBSTAT_VTAB", None),
    ("SQLITE_ENABLE_FTS3", None),
    ("SQLITE_ENABLE_FTS3_PARENTHESIS", None),
    ("SQLITE_ENABLE_FTS4", None),
    ("SQLITE_ENABLE_FTS5", None),
    ("SQLITE_ENABLE_MATH_FUNCTIONS", None),
    ("SQLITE_ENABLE_PREUPDATE_HOOK", None),
    ("SQLITE_ENABLE_RTREE", None),
    ("SQLITE_ENABLE_SESSION", None),
    ("SQLITE_ENABLE_STMTVTAB", None),
    ("SQLITE_ENABLE_UNLOCK_NOTIFY", None),
    ("SQLITE_LIKE_DOESNT_MATCH_BLOBS", None),
    ("SQLITE_MAX_SCHEMA_RETRY", Some("25")),
    ("SQLITE_MAX_VARIABLE_NUMBER", Some("250000")),
    ("SQLITE_OMIT_LOAD_EXTENSION", None),
    ("SQLITE_SECURE_DELETE", None),
    ("SQLITE_SOUNDEX", None),
    ("SQLITE_TEMP_STORE", Some("1")),
    ("SQLITE_THREADSAFE", Some("1")),
    ("SQLITE_USE_URI", Some("1")),
    ("HAVE_ISNAN", None),
    ("HAVE_USLEEP", Some("1")),
];

fn main() {
    let mut c_build = cc::Build::new();
    c_build.file("sqlite3/sqlite3.c").warnings(false);
    for (option_name, option_value) in COMPILE_OPTION_ITEMS {
        c_build.define(option_name, *option_value);
    }
    c_build.compile("nphp_sqlite3");
    let manifest_path = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    println!("cargo:include={}", manifest_path.join("sqlite3").display());
    println!("cargo:rerun-if-changed=sqlite3");
    println!("cargo:rerun-if-changed=build.rs");
}
