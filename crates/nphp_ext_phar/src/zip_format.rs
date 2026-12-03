//! Zip-based archives, ported from php-src's `ext/phar/zip.c`.

use nphp_ext_api::NativeContext;

use crate::phar_archive::SharedArchive;

/// php-src's `phar_parse_zipfile()`. Not ported yet: zip-based archives
/// fail to open.
pub(crate) fn parse_zip_archive(
    _native_context: &mut dyn NativeContext,
    _file_bytes: Vec<u8>,
    file_path: &[u8],
    _alias_name: Option<&[u8]>,
) -> Result<SharedArchive, String> {
    Err(format!(
        "phar error: zip-based phar \"{}\" cannot be read (not supported yet)",
        crate::phar_archive::describe_bytes(file_path)
    ))
}
