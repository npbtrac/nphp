//! An open archive and its manifest (php-src's `phar_archive_data` and
//! `phar_entry_info`), the request's table of open archives (php-src's
//! `phar_fname_map` and `phar_alias_map`), and reading archives: the
//! `.phar` format of `phar.c` (`phar_open_from_fp()`,
//! `phar_parse_pharfile()`), signatures (`phar_verify_signature()`) and
//! the contents of an entry (`phar_open_entry_fp()`).
//!
//! An archive's file is read into memory once when it is opened; an
//! entry's contents are read from there (and inflated) when it is opened.
//! A changed entry keeps its new contents until the archive is written
//! again (`phar_write.rs`).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::rc::Rc;

use nphp_ext_api::{NativeContext, PhpString, PhpValue};
use sha1::Digest;

use crate::phar_path::{find_bytes, is_valid_alias};

pub(crate) const API_VERSION_TEXT: &str = "1.1.1";
pub(crate) const API_VERSION_NUMBER: u32 = 0x1110;
const API_MIN_DIRECTORY: u16 = 0x1110;
const API_MIN_READ: u16 = 0x1000;
const API_VERSION_MASK: u16 = 0xFFF0;

pub(crate) const HEADER_COMPRESSION_MASK: u32 = 0x0000_F000;
pub(crate) const HEADER_SIGNATURE_FLAG: u32 = 0x0001_0000;
pub(crate) const FILE_COMPRESSION_MASK: u32 = 0x00F0_0000;
pub(crate) const FILE_COMPRESSED_GZ: u32 = 0x0010_0000;
pub(crate) const FILE_COMPRESSED_BZ2: u32 = 0x0020_0000;

pub(crate) const ENTRY_COMPRESSION_MASK: u32 = 0x0000_F000;
pub(crate) const ENTRY_COMPRESSED_GZ: u32 = 0x0000_1000;
pub(crate) const ENTRY_COMPRESSED_BZ2: u32 = 0x0000_2000;
pub(crate) const ENTRY_PERMISSION_MASK: u32 = 0x0000_01FF;
pub(crate) const DEFAULT_FILE_PERMISSION: u32 = 0x0000_01B6;
pub(crate) const DEFAULT_DIRECTORY_PERMISSION: u32 = 0x0000_01FF;

pub(crate) const SIGNATURE_MD5: u32 = 0x0001;
pub(crate) const SIGNATURE_SHA1: u32 = 0x0002;
pub(crate) const SIGNATURE_SHA256: u32 = 0x0003;
pub(crate) const SIGNATURE_SHA512: u32 = 0x0004;
pub(crate) const SIGNATURE_OPENSSL: u32 = 0x0010;
pub(crate) const SIGNATURE_OPENSSL_SHA256: u32 = 0x0011;
pub(crate) const SIGNATURE_OPENSSL_SHA512: u32 = 0x0012;

/// The fixed part of a manifest (php-src's `MANIFEST_FIXED_LEN`).
const MANIFEST_FIXED_LENGTH: usize = 18;

/// One file or directory of an archive (php-src's `phar_entry_info`).
#[derive(Clone, Debug, Default)]
pub(crate) struct PharEntry {
    /// The path inside the archive, without a leading or trailing slash.
    pub(crate) entry_name: Vec<u8>,
    pub(crate) uncompressed_size: u32,
    pub(crate) entry_timestamp: u32,
    pub(crate) compressed_size: u32,
    pub(crate) crc_checksum: u32,
    /// The compression and the permission bits.
    pub(crate) entry_flags: u32,
    /// The serialized metadata as read (php-src's tracker `str`).
    pub(crate) metadata_bytes: Option<Vec<u8>>,
    /// Metadata set since (php-src's tracker `val`).
    pub(crate) metadata_value: Option<PhpValue>,
    /// Where the stored (maybe compressed) contents start in the archive's
    /// bytes.
    pub(crate) content_offset: usize,
    /// The contents once changed (uncompressed): php-src's `PHAR_MOD`.
    pub(crate) changed_content: Option<Rc<Vec<u8>>>,
    pub(crate) inode_number: u16,
    pub(crate) is_directory: bool,
    pub(crate) is_crc_checked: bool,
    pub(crate) is_modified: bool,
    pub(crate) is_deleted: bool,
    /// A tar or zip symbolic link's target.
    pub(crate) link_target: Option<Vec<u8>>,
}

/// The entries of an archive in the order they were added (php-src's
/// `manifest` hash table).
#[derive(Clone, Debug, Default)]
pub(crate) struct PharManifest {
    entry_items: Vec<PharEntry>,
    index_map: HashMap<Vec<u8>, usize>,
}

impl PharManifest {
    pub(crate) fn find_entry(&self, entry_name: &[u8]) -> Option<&PharEntry> {
        self.index_map
            .get(entry_name)
            .map(|entry_index| &self.entry_items[*entry_index])
    }

    pub(crate) fn find_entry_mut(&mut self, entry_name: &[u8]) -> Option<&mut PharEntry> {
        self.index_map
            .get(entry_name)
            .map(|entry_index| &mut self.entry_items[*entry_index])
    }

    /// Adds an entry, or replaces the one of the same name in place.
    pub(crate) fn insert_entry(&mut self, phar_entry: PharEntry) {
        match self.index_map.get(&phar_entry.entry_name) {
            Some(entry_index) => self.entry_items[*entry_index] = phar_entry,
            None => {
                self.index_map
                    .insert(phar_entry.entry_name.clone(), self.entry_items.len());
                self.entry_items.push(phar_entry);
            }
        }
    }

    /// Adds an entry unless one of the name exists (`zend_hash_add`).
    pub(crate) fn add_new_entry(&mut self, phar_entry: PharEntry) -> bool {
        if self.index_map.contains_key(&phar_entry.entry_name) {
            return false;
        }
        self.insert_entry(phar_entry);
        true
    }

    pub(crate) fn remove_entry(&mut self, entry_name: &[u8]) -> Option<PharEntry> {
        let entry_index = self.index_map.remove(entry_name)?;
        let removed_entry = self.entry_items.remove(entry_index);
        for index_value in self.index_map.values_mut() {
            if *index_value > entry_index {
                *index_value -= 1;
            }
        }
        Some(removed_entry)
    }

    pub(crate) fn iterate_entry_items(&self) -> impl Iterator<Item = &PharEntry> {
        self.entry_items.iter()
    }

    pub(crate) fn count_entry_items(&self) -> usize {
        self.entry_items.len()
    }
}

/// An open archive (php-src's `phar_archive_data`).
#[derive(Clone, Debug, Default)]
pub(crate) struct PharArchive {
    /// The archive's full path (php-src's `fname`).
    pub(crate) file_path: Vec<u8>,
    /// The length of its file extension (`.phar`, `.phar.tar.gz`).
    pub(crate) extension_length: usize,
    /// The alias, the full path when it has none.
    pub(crate) alias_name: Vec<u8>,
    pub(crate) is_temporary_alias: bool,
    /// `"1.1.1"`.
    pub(crate) version_text: String,
    /// Where the manifest starts, after the stub (0 without a stub).
    pub(crate) halt_offset: usize,
    pub(crate) manifest: PharManifest,
    /// The folders that hold entries (php-src's `virtual_dirs`).
    pub(crate) virtual_directory_set: HashSet<Vec<u8>>,
    pub(crate) archive_flags: u32,
    pub(crate) min_timestamp: u32,
    pub(crate) max_timestamp: u32,
    /// The archive's file as read (decompressed when the whole archive
    /// was gzipped).
    pub(crate) archive_bytes: Rc<Vec<u8>>,
    pub(crate) signature_flags: u32,
    /// The signature as upper-case hex (OpenSSL: as stored).
    pub(crate) signature_text: Option<Vec<u8>>,
    pub(crate) metadata_bytes: Option<Vec<u8>>,
    pub(crate) metadata_value: Option<PhpValue>,
    /// The stub, when it was set and the archive not written since.
    pub(crate) changed_stub: Option<Vec<u8>>,
    pub(crate) is_modified: bool,
    pub(crate) is_writable: bool,
    pub(crate) is_brand_new: bool,
    /// `startBuffering()`: changes wait for `stopBuffering()`.
    pub(crate) is_buffering: bool,
    pub(crate) is_zip: bool,
    pub(crate) is_tar: bool,
    pub(crate) is_data: bool,
}

pub(crate) type SharedArchive = Rc<RefCell<PharArchive>>;

impl PharArchive {
    /// php-src's `phar_add_virtual_dirs()`.
    pub(crate) fn add_virtual_directories(&mut self, entry_name: &[u8]) {
        let mut name_length = entry_name.len();
        while let Some(slash_index) = entry_name[..name_length]
            .iter()
            .rposition(|name_byte| *name_byte == b'/')
        {
            name_length = slash_index;
            if name_length == 0 {
                break;
            }
            if !self
                .virtual_directory_set
                .insert(entry_name[..name_length].to_vec())
            {
                break;
            }
        }
    }

    /// php-src's `phar_set_inode()`: a 16-bit hash of the archive's path
    /// and the entry's name.
    pub(crate) fn compute_inode_number(&self, entry_name: &[u8]) -> u16 {
        let mut hash_input = self.file_path.clone();
        hash_input.extend_from_slice(entry_name);
        hash_input.truncate(4096);
        let mut hash_value: u64 = 5381;
        for hash_byte in hash_input {
            hash_value = hash_value
                .wrapping_mul(33)
                .wrapping_add(u64::from(hash_byte));
        }
        hash_value as u16
    }

    /// The archive's display name in errors.
    pub(crate) fn describe_file_path(&self) -> String {
        PhpString::from(self.file_path.as_slice()).convert_to_lossy_text()
    }
}

/// The open archives of the request.
#[derive(Default)]
pub(crate) struct PharRegistry {
    /// By full path, in the order they were opened.
    archive_items: Vec<(Vec<u8>, SharedArchive)>,
    alias_map: HashMap<Vec<u8>, SharedArchive>,
    /// `Phar::interceptFileFuncs()` was called.
    pub(crate) is_intercepted: bool,
    /// The folder of the first file included from an archive (php-src's
    /// `PHAR_G(cwd)`), for relative includes.
    pub(crate) include_directory: Option<Vec<u8>>,
    pub(crate) is_directory_set: bool,
}

impl PharRegistry {
    pub(crate) fn find_archive(&self, file_path: &[u8]) -> Option<SharedArchive> {
        self.archive_items
            .iter()
            .find(|(archive_path, _)| archive_path.as_slice() == file_path)
            .map(|(_, shared_archive)| shared_archive.clone())
    }

    pub(crate) fn find_alias(&self, alias_name: &[u8]) -> Option<SharedArchive> {
        self.alias_map.get(alias_name).cloned()
    }

    pub(crate) fn collect_archive_items(&self) -> Vec<SharedArchive> {
        self.archive_items
            .iter()
            .map(|(_, shared_archive)| shared_archive.clone())
            .collect()
    }

    pub(crate) fn add_archive(&mut self, shared_archive: &SharedArchive) {
        let file_path = shared_archive.borrow().file_path.clone();
        self.archive_items
            .retain(|(archive_path, _)| *archive_path != file_path);
        self.archive_items.push((file_path, shared_archive.clone()));
    }

    pub(crate) fn remove_archive(&mut self, file_path: &[u8]) {
        self.archive_items
            .retain(|(archive_path, _)| archive_path.as_slice() != file_path);
        self.alias_map.retain(|_, shared_archive| {
            shared_archive.try_borrow().map_or(true, |archive_data| {
                archive_data.file_path.as_slice() != file_path
            })
        });
    }

    pub(crate) fn set_alias(&mut self, alias_name: &[u8], shared_archive: &SharedArchive) {
        self.alias_map
            .insert(alias_name.to_vec(), shared_archive.clone());
    }

    pub(crate) fn remove_alias(&mut self, alias_name: &[u8]) {
        self.alias_map.remove(alias_name);
    }
}

pub(crate) fn read_phar_registry(native_context: &mut dyn NativeContext) -> &mut PharRegistry {
    native_context
        .get_extension_state()
        .get_state::<PharRegistry>()
}

/// `zend_ini_parse_bool()` of a setting.
pub(crate) fn read_bool_setting(native_context: &dyn NativeContext, setting_name: &str) -> bool {
    native_context
        .read_ini_value(setting_name)
        .is_some_and(|setting_value| parse_ini_bool(setting_value.get_byte_slice()))
}

/// php-src's `zend_ini_parse_bool()`: "true", "yes" and "on", or a
/// number (C's `atoi()`) other than 0.
pub(crate) fn parse_ini_bool(setting_bytes: &[u8]) -> bool {
    let lower_text = setting_bytes.to_ascii_lowercase();
    if matches!(lower_text.as_slice(), b"on" | b"yes" | b"true") {
        return true;
    }
    let trimmed_text = lower_text.trim_ascii_start();
    let digit_text = trimmed_text
        .strip_prefix(b"-")
        .or_else(|| trimmed_text.strip_prefix(b"+"))
        .unwrap_or(trimmed_text);
    digit_text
        .iter()
        .take_while(|setting_byte| setting_byte.is_ascii_digit())
        .any(|setting_byte| *setting_byte != b'0')
}

pub(crate) fn is_readonly_setting(native_context: &dyn NativeContext) -> bool {
    read_bool_setting(native_context, "phar.readonly")
}

/// The full path of a file (php-src's `expand_filepath()`).
pub(crate) fn expand_archive_path(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
) -> Option<Vec<u8>> {
    let file_access = native_context.get_file_access();
    nphp_ext_api::virtual_path::expand_file_path(&*file_access, path_bytes)
}

/// php-src's `phar_get_archive()`: an open archive by alias or path.
pub(crate) fn find_open_archive(
    native_context: &mut dyn NativeContext,
    file_name: &[u8],
    alias_name: Option<&[u8]>,
) -> Result<Option<SharedArchive>, String> {
    let alias_name = alias_name.filter(|alias_name| !alias_name.is_empty());
    if let Some(alias_name) = alias_name
        && let Some(shared_archive) = read_phar_registry(native_context).find_alias(alias_name)
    {
        let archive_path = shared_archive.borrow().file_path.clone();
        if !file_name.is_empty() && archive_path != file_name {
            return Err(format!(
                "alias \"{}\" is already used for archive \"{}\" cannot be overloaded with \"{}\"",
                describe_bytes(alias_name),
                describe_bytes(&archive_path),
                describe_bytes(file_name)
            ));
        }
        return Ok(Some(shared_archive));
    }
    if file_name.is_empty() {
        return Ok(None);
    }
    let found_archive = read_phar_registry(native_context)
        .find_archive(file_name)
        .or_else(|| read_phar_registry(native_context).find_alias(file_name));
    if let Some(shared_archive) = found_archive {
        if let Some(alias_name) = alias_name {
            let (is_temporary_alias, old_alias) = {
                let archive_data = shared_archive.borrow();
                (
                    archive_data.is_temporary_alias,
                    archive_data.alias_name.clone(),
                )
            };
            if !is_temporary_alias && old_alias != alias_name {
                return Err(format!(
                    "alias \"{}\" is already used for archive \"{}\" cannot be overloaded with \"{}\"",
                    describe_bytes(alias_name),
                    describe_bytes(&shared_archive.borrow().file_path),
                    describe_bytes(file_name)
                ));
            }
            let phar_registry = read_phar_registry(native_context);
            phar_registry.remove_alias(&old_alias);
            phar_registry.set_alias(alias_name, &shared_archive);
        }
        return Ok(Some(shared_archive));
    }
    let Some(real_path) = expand_archive_path(native_context, file_name) else {
        return Ok(None);
    };
    let found_archive = read_phar_registry(native_context).find_archive(&real_path);
    if let Some(shared_archive) = &found_archive
        && let Some(alias_name) = alias_name
    {
        read_phar_registry(native_context).set_alias(alias_name, shared_archive);
    }
    Ok(found_archive)
}

/// php-src's `phar_open_parsed_phar()`.
pub(crate) fn find_parsed_archive(
    native_context: &mut dyn NativeContext,
    file_name: &[u8],
    alias_name: Option<&[u8]>,
    is_data: bool,
) -> Result<Option<SharedArchive>, String> {
    let Some(shared_archive) = find_open_archive(native_context, file_name, alias_name)? else {
        return Ok(None);
    };
    if alias_name.is_some_and(|alias_name| !alias_name.is_empty())
        && shared_archive.borrow().file_path != file_name
    {
        return Ok(None);
    }
    if !is_data {
        let archive_data = shared_archive.borrow();
        if archive_data.halt_offset == 0
            && !archive_data.is_brand_new
            && (archive_data.is_tar || archive_data.is_zip)
            && is_readonly_setting(native_context)
            && archive_data
                .manifest
                .find_entry(b".phar/stub.php")
                .is_none()
        {
            return Err(format!(
                "'{}' is not a phar archive. Use PharData::__construct() for a standard zip or tar archive",
                describe_bytes(file_name)
            ));
        }
    }
    Ok(Some(shared_archive))
}

/// php-src's `phar_open_from_filename()`: an open archive, or the file
/// read and parsed. `Err(None)` fails without a message.
pub(crate) fn open_archive_file(
    native_context: &mut dyn NativeContext,
    file_name: &[u8],
    alias_name: Option<&[u8]>,
    report_errors: bool,
) -> Result<SharedArchive, Option<String>> {
    let is_data = find_bytes(file_name, b".phar").is_none();
    match find_parsed_archive(native_context, file_name, alias_name, is_data) {
        Ok(Some(shared_archive)) => return Ok(shared_archive),
        Ok(None) => {}
        Err(error_message) => return Err(Some(error_message)),
    }
    let Some((real_path, file_bytes)) = read_archive_file(native_context, file_name) else {
        return Err(report_errors.then(|| {
            format!(
                "unable to open phar for reading \"{}\"",
                describe_bytes(file_name)
            )
        }));
    };
    parse_archive_bytes(native_context, file_bytes, &real_path, alias_name).map_err(Some)
}

/// Reads an archive's file: its full path and its bytes.
pub(crate) fn read_archive_file(
    native_context: &mut dyn NativeContext,
    file_name: &[u8],
) -> Option<(Vec<u8>, Vec<u8>)> {
    if file_name.contains(&0) || nphp_ext_api::php_stream::has_wrapper_scheme(file_name) {
        return None;
    }
    let real_path = expand_archive_path(native_context, file_name)?;
    let file_access = native_context.get_file_access();
    let file_path = Path::new(OsStr::from_bytes(&real_path));
    if file_access.is_directory_path(file_path) {
        return None;
    }
    let file_bytes = file_access.read_file_bytes(file_path).ok()?;
    nphp_ext_api::php_stream::consume_stream_id();
    Some((real_path, file_bytes))
}

/// php-src's `phar_open_from_fp()`: the kind of archive (gzipped or
/// bzipped as a whole, zip, tar, or a stub and `__HALT_COMPILER();`),
/// parsed and registered.
pub(crate) fn parse_archive_bytes(
    native_context: &mut dyn NativeContext,
    mut file_bytes: Vec<u8>,
    file_path: &[u8],
    alias_name: Option<&[u8]>,
) -> Result<SharedArchive, String> {
    let fail_with = |message_text: &str| message_text.replace("%s", &describe_bytes(file_path));
    let mut compression_flag = 0;
    let mut decompress_count = 0;
    loop {
        if file_bytes.starts_with(b"\x1f\x8b\x08") {
            decompress_count += 1;
            match crate::phar_compress::inflate_bytes(
                &file_bytes,
                crate::phar_compress::GZIP_WINDOW,
            ) {
                Some(inflated_bytes) => file_bytes = inflated_bytes,
                None => {
                    return Err(fail_with(
                        "unable to decompress gzipped phar archive \"%s\" to temporary file",
                    ));
                }
            }
            compression_flag = FILE_COMPRESSED_GZ;
            if decompress_count >= 3 {
                return Err(fail_with(
                    "unable to decompress gzipped phar archive \"%s\"",
                ));
            }
            continue;
        }
        if file_bytes.starts_with(b"BZh") {
            return Err(fail_with(
                "unable to decompress bzipped phar archive \"%s\" to temporary file, enable bz2 extension in php.ini",
            ));
        }
        break;
    }
    if file_bytes.len() < 18 && !file_bytes.starts_with(b"PK\x03\x04") {
        return Err(fail_with(
            "internal corruption of phar \"%s\" (truncated entry)",
        ));
    }
    if file_bytes.starts_with(b"PK\x03\x04") {
        return crate::zip_format::parse_zip_archive(
            native_context,
            file_bytes,
            file_path,
            alias_name,
        );
    }
    if file_bytes.len() >= 512 && crate::tar_format::is_tar_header(&file_bytes[..512]) {
        return crate::tar_format::parse_tar_archive(
            native_context,
            file_bytes,
            file_path,
            alias_name,
            compression_flag,
        );
    }
    let halt_token = b"__halt_compiler();";
    let lower_bytes = file_bytes.to_ascii_lowercase();
    let Some(token_index) = find_bytes(&lower_bytes, halt_token) else {
        return Err(fail_with(
            "internal corruption of phar \"%s\" (__HALT_COMPILER(); not found)",
        ));
    };
    parse_phar_format(
        native_context,
        file_bytes,
        file_path,
        alias_name,
        token_index + halt_token.len(),
        compression_flag,
    )
}

fn read_u32_le(source_bytes: &[u8], byte_offset: usize) -> u32 {
    u32::from_le_bytes([
        source_bytes[byte_offset],
        source_bytes[byte_offset + 1],
        source_bytes[byte_offset + 2],
        source_bytes[byte_offset + 3],
    ])
}

/// php-src's `phar_parse_pharfile()`.
fn parse_phar_format(
    native_context: &mut dyn NativeContext,
    file_bytes: Vec<u8>,
    file_path: &[u8],
    alias_name: Option<&[u8]>,
    mut halt_offset: usize,
    compression_flag: u32,
) -> Result<SharedArchive, String> {
    let fail_with = |message_text: &str| message_text.replace("%s", &describe_bytes(file_path));
    let truncated_stub = "internal corruption of phar \"%s\" (truncated manifest at stub end)";
    if halt_offset + 3 > file_bytes.len() {
        return Err(fail_with(truncated_stub));
    }
    if matches!(file_bytes[halt_offset], b' ' | b'\n')
        && file_bytes[halt_offset + 1] == b'?'
        && file_bytes[halt_offset + 2] == b'>'
    {
        halt_offset += 3;
        let Some(next_byte) = file_bytes.get(halt_offset).copied() else {
            return Err(fail_with(truncated_stub));
        };
        if next_byte == b'\r' {
            if file_bytes.get(halt_offset + 1) != Some(&b'\n') {
                return Err(fail_with(truncated_stub));
            }
            halt_offset += 2;
        } else if next_byte == b'\n' {
            halt_offset += 1;
        }
    }
    if halt_offset + 4 > file_bytes.len() {
        return Err(fail_with(
            "internal corruption of phar \"%s\" (truncated manifest at manifest length)",
        ));
    }
    let manifest_length = read_u32_le(&file_bytes, halt_offset) as usize;
    if manifest_length > 1_048_576 * 100 {
        return Err(fail_with(
            "manifest cannot be larger than 100 MB in phar \"%s\"",
        ));
    }
    let manifest_start = halt_offset + 4;
    let truncated_header = "internal corruption of phar \"%s\" (truncated manifest header)";
    if manifest_length < MANIFEST_FIXED_LENGTH
        || manifest_start + manifest_length > file_bytes.len()
    {
        return Err(fail_with(truncated_header));
    }
    let manifest_bytes = &file_bytes[manifest_start..manifest_start + manifest_length];
    let mut read_offset = 0;
    let entry_count = read_u32_le(manifest_bytes, 0) as usize;
    read_offset += 4;
    if entry_count == 0 {
        return Err(fail_with(
            "in phar \"%s\", manifest claims to have zero entries.  Phars must have at least 1 entry",
        ));
    }
    let manifest_version = u16::from_be_bytes([manifest_bytes[4], manifest_bytes[5]]);
    read_offset += 2;
    if (manifest_version & API_VERSION_MASK) < API_MIN_READ {
        return Err(format!(
            "phar \"{}\" is API version {}.{}.{}, and cannot be processed",
            describe_bytes(file_path),
            manifest_version >> 12,
            (manifest_version >> 8) & 0xF,
            (manifest_version >> 4) & 0x0F
        ));
    }
    let mut manifest_flags = read_u32_le(manifest_bytes, read_offset);
    read_offset += 4;
    manifest_flags &= !HEADER_COMPRESSION_MASK;
    manifest_flags &= !FILE_COMPRESSION_MASK;
    manifest_flags |= compression_flag;
    let mut signature_flags = 0;
    let mut signature_text = None;
    if manifest_flags & HEADER_SIGNATURE_FLAG != 0 {
        let (verified_flags, verified_text) =
            check_phar_signature(native_context, &file_bytes, file_path)?;
        signature_flags = verified_flags;
        signature_text = Some(verified_text);
    } else if read_bool_setting(native_context, "phar.require_hash") {
        return Err(format!(
            "phar \"{}\" does not have a signature",
            describe_bytes(file_path)
        ));
    }
    if read_offset + 4 > manifest_length {
        return Err(fail_with(truncated_header));
    }
    let stored_alias_length = read_u32_le(manifest_bytes, read_offset) as usize;
    read_offset += 4;
    if read_offset + stored_alias_length > manifest_length {
        return Err(fail_with(
            "internal corruption of phar \"%s\" (buffer overrun)",
        ));
    }
    if manifest_length < MANIFEST_FIXED_LENGTH + stored_alias_length {
        return Err(fail_with(truncated_header));
    }
    let mut chosen_alias = alias_name
        .filter(|alias_name| !alias_name.is_empty())
        .map(<[u8]>::to_vec);
    let mut does_register_alias = false;
    let mut is_temporary_alias = false;
    if stored_alias_length > 0 {
        let stored_alias = &manifest_bytes[read_offset..read_offset + stored_alias_length];
        if let Some(given_alias) = &chosen_alias
            && given_alias.as_slice() != stored_alias
        {
            return Err(format!(
                "cannot load phar \"{}\" with implicit alias \"{}\" under different alias \"{}\"",
                describe_bytes(file_path),
                describe_bytes(stored_alias),
                describe_bytes(given_alias)
            ));
        }
        chosen_alias = Some(stored_alias.to_vec());
        read_offset += stored_alias_length;
        does_register_alias = true;
    } else if chosen_alias.is_some() {
        does_register_alias = true;
        is_temporary_alias = true;
    }
    if entry_count > (manifest_length - MANIFEST_FIXED_LENGTH - stored_alias_length) / (5 * 4 + 1) {
        return Err(fail_with(
            "internal corruption of phar \"%s\" (too many manifest entries for size of manifest)",
        ));
    }
    if read_offset + 4 > manifest_length {
        return Err(fail_with(truncated_header));
    }
    let metadata_length = read_u32_le(manifest_bytes, read_offset) as usize;
    read_offset += 4;
    if metadata_length > manifest_length - read_offset {
        return Err(fail_with(
            "internal corruption of phar \"%s\" (trying to read past buffer end)",
        ));
    }
    let mut phar_archive = PharArchive {
        file_path: file_path.to_vec(),
        ..PharArchive::default()
    };
    if metadata_length > 0 {
        phar_archive.metadata_bytes =
            Some(manifest_bytes[read_offset..read_offset + metadata_length].to_vec());
    }
    read_offset += metadata_length;
    let mut content_offset = halt_offset + manifest_length + 4;
    let first_offset = content_offset;
    let truncated_entry = "internal corruption of phar \"%s\" (truncated manifest entry)";
    for _ in 0..entry_count {
        if read_offset + 28 > manifest_length {
            return Err(fail_with(truncated_entry));
        }
        let mut name_length = read_u32_le(manifest_bytes, read_offset) as usize;
        read_offset += 4;
        if name_length == 0 {
            return Err(fail_with("zero-length filename encountered in phar \"%s\""));
        }
        if name_length > manifest_length - read_offset - 24 {
            return Err(fail_with(truncated_entry));
        }
        let is_directory = (manifest_version & API_VERSION_MASK) >= API_MIN_DIRECTORY
            && manifest_bytes[read_offset + name_length - 1] == b'/';
        let raw_name = manifest_bytes[read_offset..read_offset + name_length].to_vec();
        phar_archive.add_virtual_directories(&raw_name);
        read_offset += name_length;
        let mut phar_entry = PharEntry {
            uncompressed_size: read_u32_le(manifest_bytes, read_offset),
            entry_timestamp: read_u32_le(manifest_bytes, read_offset + 4),
            compressed_size: read_u32_le(manifest_bytes, read_offset + 8),
            crc_checksum: read_u32_le(manifest_bytes, read_offset + 12),
            entry_flags: read_u32_le(manifest_bytes, read_offset + 16),
            is_directory,
            ..PharEntry::default()
        };
        read_offset += 20;
        if content_offset == first_offset {
            phar_archive.min_timestamp = phar_entry.entry_timestamp;
            phar_archive.max_timestamp = phar_entry.entry_timestamp;
        } else if phar_archive.min_timestamp > phar_entry.entry_timestamp {
            phar_archive.min_timestamp = phar_entry.entry_timestamp;
        } else if phar_archive.max_timestamp < phar_entry.entry_timestamp {
            phar_archive.max_timestamp = phar_entry.entry_timestamp;
        }
        if is_directory {
            name_length -= 1;
            phar_entry.entry_flags |= DEFAULT_DIRECTORY_PERMISSION;
        }
        phar_entry.entry_name = raw_name[..name_length].to_vec();
        if read_offset + 4 > manifest_length {
            return Err(fail_with(truncated_entry));
        }
        let entry_metadata_length = read_u32_le(manifest_bytes, read_offset) as usize;
        read_offset += 4;
        if entry_metadata_length > manifest_length - read_offset {
            return Err(fail_with(truncated_entry));
        }
        if entry_metadata_length > 0 {
            phar_entry.metadata_bytes =
                Some(manifest_bytes[read_offset..read_offset + entry_metadata_length].to_vec());
        }
        read_offset += entry_metadata_length;
        phar_entry.content_offset = content_offset;
        content_offset += phar_entry.compressed_size as usize;
        match phar_entry.entry_flags & ENTRY_COMPRESSION_MASK {
            ENTRY_COMPRESSED_GZ => {}
            ENTRY_COMPRESSED_BZ2 => {
                return Err(fail_with(
                    "bz2 extension is required for bzip2 compressed .phar file \"%s\"",
                ));
            }
            _ => {
                if phar_entry.uncompressed_size != phar_entry.compressed_size {
                    return Err(fail_with(
                        "internal corruption of phar \"%s\" (compressed and uncompressed size does not match for uncompressed entry)",
                    ));
                }
            }
        }
        manifest_flags |= phar_entry.entry_flags & ENTRY_COMPRESSION_MASK;
        phar_entry.is_crc_checked = manifest_flags & HEADER_SIGNATURE_FLAG != 0;
        phar_entry.inode_number = phar_archive.compute_inode_number(&phar_entry.entry_name);
        phar_archive.manifest.add_new_entry(phar_entry);
    }
    phar_archive.version_text = format!(
        "{}.{}.{}",
        manifest_version >> 12,
        (manifest_version >> 8) & 0xF,
        (manifest_version >> 4) & 0xF
    );
    phar_archive.halt_offset = halt_offset;
    phar_archive.archive_flags = manifest_flags;
    phar_archive.extension_length = find_extension_length(file_path);
    phar_archive.signature_flags = signature_flags;
    phar_archive.signature_text = signature_text;
    phar_archive.archive_bytes = Rc::new(file_bytes);
    register_parsed_archive(
        native_context,
        phar_archive,
        chosen_alias,
        does_register_alias,
        is_temporary_alias,
    )
}

/// The length of a path's file extension as php-src finds it after
/// parsing: from the first dot of the last part (past a leading dot).
pub(crate) fn find_extension_length(file_path: &[u8]) -> usize {
    let Some(slash_index) = file_path.iter().rposition(|path_byte| *path_byte == b'/') else {
        return 0;
    };
    let name_part = &file_path[slash_index..];
    let mut dot_index = name_part.iter().position(|path_byte| *path_byte == b'.');
    if dot_index == Some(0) {
        dot_index = name_part[1..]
            .iter()
            .position(|path_byte| *path_byte == b'.')
            .map(|found_index| found_index + 1);
    }
    dot_index.map_or(0, |dot_index| name_part.len() - dot_index)
}

/// The end of `phar_parse_pharfile()` (and of the tar and zip parsers):
/// the alias is checked and registered, and the archive with it.
pub(crate) fn register_parsed_archive(
    native_context: &mut dyn NativeContext,
    mut phar_archive: PharArchive,
    chosen_alias: Option<Vec<u8>>,
    does_register_alias: bool,
    is_temporary_alias: bool,
) -> Result<SharedArchive, String> {
    phar_archive.alias_name = chosen_alias
        .clone()
        .unwrap_or_else(|| phar_archive.file_path.clone());
    phar_archive.is_writable = !is_readonly_setting(native_context) || phar_archive.is_data;
    let shared_archive = if does_register_alias {
        phar_archive.is_temporary_alias = is_temporary_alias;
        let alias_name = phar_archive.alias_name.clone();
        if !is_valid_alias(&alias_name) {
            return Err(format!(
                "Cannot open archive \"{}\", invalid alias",
                phar_archive.describe_file_path()
            ));
        }
        if let Some(other_archive) = read_phar_registry(native_context).find_alias(&alias_name)
            && !free_alias(native_context, &other_archive, &alias_name)
        {
            return Err(format!(
                "Cannot open archive \"{}\", alias is already in use by existing archive",
                phar_archive.describe_file_path()
            ));
        }
        let shared_archive = Rc::new(RefCell::new(phar_archive));
        read_phar_registry(native_context).set_alias(&alias_name, &shared_archive);
        shared_archive
    } else {
        phar_archive.is_temporary_alias = true;
        Rc::new(RefCell::new(phar_archive))
    };
    read_phar_registry(native_context).add_archive(&shared_archive);
    Ok(shared_archive)
}

/// php-src's `phar_free_alias()`: an alias of an archive that nothing
/// uses any more can be taken. nphp keeps archives for the whole request
/// (php-src frees them with their last user), so an alias in use stays.
pub(crate) fn free_alias(
    native_context: &mut dyn NativeContext,
    other_archive: &SharedArchive,
    alias_name: &[u8],
) -> bool {
    // An archive is used when a `Phar` object or a stream holds it beside
    // the registry (php-src's refcount).
    if Rc::strong_count(other_archive) > 3 {
        return false;
    }
    let file_path = other_archive.borrow().file_path.clone();
    let phar_registry = read_phar_registry(native_context);
    phar_registry.remove_alias(alias_name);
    phar_registry.remove_archive(&file_path);
    true
}

/// php-src's signature check of a `.phar` file: the signature's type and
/// its text (`phar_verify_signature()`).
fn check_phar_signature(
    native_context: &mut dyn NativeContext,
    file_bytes: &[u8],
    file_path: &[u8],
) -> Result<(u32, Vec<u8>), String> {
    let path_text = describe_bytes(file_path);
    let broken_signature = || format!("phar \"{path_text}\" has a broken signature");
    let file_length = file_bytes.len();
    if file_length < 8 || file_length - 8 < 20 || &file_bytes[file_length - 4..] != b"GBMB" {
        return Err(broken_signature());
    }
    let signature_flags = read_u32_le(file_bytes, file_length - 8);
    let digest_length = match signature_flags {
        SIGNATURE_SHA512 => 64,
        SIGNATURE_SHA256 => 32,
        SIGNATURE_SHA1 => 20,
        SIGNATURE_MD5 => 16,
        SIGNATURE_OPENSSL | SIGNATURE_OPENSSL_SHA256 | SIGNATURE_OPENSSL_SHA512 => {
            if file_length < 12 {
                return Err(format!(
                    "phar \"{path_text}\" openssl signature length could not be read"
                ));
            }
            let signature_length = read_u32_le(file_bytes, file_length - 12) as usize;
            if signature_length + 12 > file_length {
                return Err(format!(
                    "phar \"{path_text}\" openssl signature could not be read"
                ));
            }
            let end_of_phar = file_length - 12 - signature_length;
            let error_text = check_signature_type(native_context, file_path, signature_flags)
                .err()
                .unwrap_or_else(|| "openssl not loaded".to_string());
            let _ = end_of_phar;
            return Err(format!(
                "phar \"{path_text}\" openssl signature could not be verified: {error_text}"
            ));
        }
        _ => {
            return Err(format!(
                "phar \"{path_text}\" has a broken or unsupported signature"
            ));
        }
    };
    if file_length < 8 + digest_length {
        return Err(broken_signature());
    }
    let end_of_phar = file_length - 8 - digest_length;
    let stored_digest = &file_bytes[end_of_phar..end_of_phar + digest_length];
    let type_name = match signature_flags {
        SIGNATURE_SHA512 => "SHA512",
        SIGNATURE_SHA256 => "SHA256",
        SIGNATURE_SHA1 => "SHA1",
        _ => "MD5",
    };
    let verify_result =
        check_signature_type(native_context, file_path, signature_flags).and_then(|()| {
            let computed_digest =
                compute_signature_digest(signature_flags, &file_bytes[..end_of_phar]);
            if computed_digest.as_slice() == stored_digest {
                Ok(convert_to_hex(&computed_digest))
            } else {
                Err("broken signature".to_string())
            }
        });
    verify_result
        .map(|signature_text| (signature_flags, signature_text))
        .map_err(|error_text| {
            format!(
                "phar \"{path_text}\" {type_name} signature could not be verified: {error_text}"
            )
        })
}

/// php-src refuses a hash signature when an OpenSSL public key lies beside
/// the archive.
fn check_signature_type(
    native_context: &mut dyn NativeContext,
    file_path: &[u8],
    signature_flags: u32,
) -> Result<(), String> {
    let is_openssl = matches!(
        signature_flags,
        SIGNATURE_OPENSSL | SIGNATURE_OPENSSL_SHA256 | SIGNATURE_OPENSSL_SHA512
    );
    if is_openssl {
        return Err("openssl not loaded".to_string());
    }
    let mut key_path = file_path.to_vec();
    key_path.extend_from_slice(b".pubkey");
    if native_context
        .get_file_access()
        .is_path_present(Path::new(OsStr::from_bytes(&key_path)))
    {
        return Err("openssl public key found, but the signature does not use openssl".to_string());
    }
    Ok(())
}

pub(crate) fn compute_signature_digest(signature_flags: u32, signed_bytes: &[u8]) -> Vec<u8> {
    match signature_flags {
        SIGNATURE_SHA512 => sha2::Sha512::digest(signed_bytes).to_vec(),
        SIGNATURE_SHA256 => sha2::Sha256::digest(signed_bytes).to_vec(),
        SIGNATURE_MD5 => md5::Md5::digest(signed_bytes).to_vec(),
        _ => sha1::Sha1::digest(signed_bytes).to_vec(),
    }
}

/// php-src's `phar_hex_str()`.
pub(crate) fn convert_to_hex(digest_bytes: &[u8]) -> Vec<u8> {
    const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";
    let mut hex_text = Vec::with_capacity(digest_bytes.len() * 2);
    for digest_byte in digest_bytes {
        hex_text.push(HEX_DIGITS[usize::from(digest_byte >> 4)]);
        hex_text.push(HEX_DIGITS[usize::from(digest_byte & 0x0F)]);
    }
    hex_text
}

/// An entry's uncompressed contents (php-src's `phar_open_entry_fp()`
/// and `phar_postprocess_file()`): read from the archive, inflated, and
/// checked against its CRC32 the first time.
pub(crate) fn read_entry_content(
    shared_archive: &SharedArchive,
    entry_name: &[u8],
) -> Result<Rc<Vec<u8>>, String> {
    let mut archive_data = shared_archive.borrow_mut();
    let archive_bytes = archive_data.archive_bytes.clone();
    let file_text = archive_data.describe_file_path();
    let is_zip = archive_data.is_zip;
    let Some(phar_entry) = archive_data.manifest.find_entry_mut(entry_name) else {
        return Err(format!(
            "phar error: \"{}\" is not a file in phar \"{}\"",
            describe_bytes(entry_name),
            file_text
        ));
    };
    if let Some(changed_content) = &phar_entry.changed_content {
        return Ok(changed_content.clone());
    }
    let name_text = describe_bytes(&phar_entry.entry_name);
    let size_mismatch = || {
        format!(
            "phar error: internal corruption of phar \"{file_text}\" (actual filesize mismatch on file \"{name_text}\")"
        )
    };
    let stored_start = phar_entry.content_offset;
    let stored_end = stored_start.saturating_add(phar_entry.compressed_size as usize);
    let Some(stored_bytes) = archive_bytes.get(stored_start..stored_end) else {
        return Err(size_mismatch());
    };
    let content_bytes = match phar_entry.entry_flags & ENTRY_COMPRESSION_MASK {
        ENTRY_COMPRESSED_GZ => {
            match crate::phar_compress::inflate_bytes(
                stored_bytes,
                crate::phar_compress::RAW_WINDOW,
            ) {
                Some(inflated_bytes) => inflated_bytes,
                None => return Err(size_mismatch()),
            }
        }
        ENTRY_COMPRESSED_BZ2 => {
            return Err(format!(
                "phar error: unable to read phar \"{file_text}\" (cannot create bzip2.decompress filter while decompressing file \"{name_text}\")"
            ));
        }
        _ => stored_bytes.to_vec(),
    };
    if content_bytes.len() != phar_entry.uncompressed_size as usize {
        return Err(size_mismatch());
    }
    if !phar_entry.is_crc_checked {
        if crate::phar_compress::compute_crc32(&content_bytes) != phar_entry.crc_checksum {
            return Err(format!(
                "phar error: internal corruption of {} \"{file_text}\" (crc32 mismatch on file \"{name_text}\")",
                if is_zip { "zip-based phar" } else { "phar" }
            ));
        }
        phar_entry.is_crc_checked = true;
    }
    Ok(Rc::new(content_bytes))
}

/// The stub of an archive: the bytes before `halt_offset`, or the tar or
/// zip archive's `.phar/stub.php`.
pub(crate) fn read_archive_stub(shared_archive: &SharedArchive) -> Result<Vec<u8>, String> {
    let (is_tar_or_zip, halt_offset, archive_bytes, changed_stub) = {
        let archive_data = shared_archive.borrow();
        (
            archive_data.is_tar || archive_data.is_zip,
            archive_data.halt_offset,
            archive_data.archive_bytes.clone(),
            archive_data.changed_stub.clone(),
        )
    };
    if let Some(changed_stub) = changed_stub {
        return Ok(changed_stub);
    }
    if is_tar_or_zip {
        if shared_archive
            .borrow()
            .manifest
            .find_entry(b".phar/stub.php")
            .is_none()
        {
            return Ok(Vec::new());
        }
        return read_entry_content(shared_archive, b".phar/stub.php")
            .map(|stub_bytes| stub_bytes.to_vec());
    }
    Ok(archive_bytes
        .get(..halt_offset.min(archive_bytes.len()))
        .unwrap_or_default()
        .to_vec())
}

pub(crate) fn describe_bytes(byte_slice: &[u8]) -> String {
    PhpString::from(byte_slice).convert_to_lossy_text()
}
