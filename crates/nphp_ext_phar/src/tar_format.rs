//! Tar-based archives, ported from php-src's `ext/phar/tar.c`.

use nphp_ext_api::NativeContext;

use crate::phar_archive::SharedArchive;

/// php-src's `phar_tar_number()`: an octal field, stopping at the first
/// byte that isn't an octal digit.
pub(crate) fn read_octal_number(field_bytes: &[u8]) -> u32 {
    let mut number_value: u32 = 0;
    for field_byte in field_bytes {
        if !(b'0'..=b'7').contains(field_byte) {
            break;
        }
        number_value = number_value
            .wrapping_mul(8)
            .wrapping_add(u32::from(field_byte - b'0'));
    }
    number_value
}

/// php-src's `phar_tar_checksum()`: the header's bytes summed, with the
/// checksum field counted as spaces.
pub(crate) fn compute_header_checksum(header_bytes: &[u8]) -> u32 {
    header_bytes
        .iter()
        .enumerate()
        .take(512)
        .map(|(byte_index, header_byte)| {
            if (148..156).contains(&byte_index) {
                u32::from(b' ')
            } else {
                u32::from(*header_byte)
            }
        })
        .sum()
}

/// php-src's `phar_is_tar()`: the first block is a tar header whose
/// checksum matches.
pub(crate) fn is_tar_header(header_bytes: &[u8]) -> bool {
    if header_bytes.len() < 512 {
        return false;
    }
    let stored_checksum = read_octal_number(&header_bytes[148..156]);
    // php-src also refuses a file whose name says it is a phar.
    stored_checksum == compute_header_checksum(header_bytes)
}

/// php-src's `phar_parse_tarfile()`. Not ported yet: tar-based archives
/// fail to open.
pub(crate) fn parse_tar_archive(
    _native_context: &mut dyn NativeContext,
    _file_bytes: Vec<u8>,
    file_path: &[u8],
    _alias_name: Option<&[u8]>,
    _compression_flag: u32,
) -> Result<SharedArchive, String> {
    Err(format!(
        "phar error: tar-based phar \"{}\" cannot be read (not supported yet)",
        crate::phar_archive::describe_bytes(file_path)
    ))
}
