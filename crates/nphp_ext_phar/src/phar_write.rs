//! Changing archives: new entries (php-src's
//! `phar_get_or_create_entry_data()`), the default stub
//! (`phar_create_default_stub()`) and writing a `.phar` file again
//! (`phar_flush_ex()`).

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::rc::Rc;

use nphp_ext_api::{FileWriteMode, NativeContext, NativeContextShortcut, PhpValue};

use crate::default_stub;
use crate::phar_archive::{
    API_VERSION_NUMBER, DEFAULT_FILE_PERMISSION, ENTRY_COMPRESSED_BZ2, ENTRY_COMPRESSED_GZ,
    ENTRY_COMPRESSION_MASK, FILE_COMPRESSED_GZ, HEADER_SIGNATURE_FLAG, PharEntry,
    SIGNATURE_OPENSSL, SIGNATURE_OPENSSL_SHA256, SIGNATURE_OPENSSL_SHA512, SIGNATURE_SHA256,
    SharedArchive, compute_signature_digest, convert_to_hex, describe_bytes, is_readonly_setting,
    read_entry_content,
};
use crate::phar_compress::{GZIP_WRITE_WINDOW, RAW_WINDOW, compute_crc32, deflate_bytes};
use crate::phar_path::{PathCheckResult, check_entry_path, find_bytes, is_magic_phar_path};

/// `PHAR_API_VERSION_NODIR`.
const API_VERSION_WITHOUT_DIRECTORIES: u32 = 0x1100;

/// php-src's `phar_create_default_stub()`.
pub(crate) fn create_default_stub(
    index_file: Option<&[u8]>,
    web_index: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let index_file = index_file.unwrap_or(b"index.php");
    let web_index = web_index.unwrap_or(b"index.php");
    if index_file.len() > 400 {
        return Err(format!(
            "Illegal filename passed in for stub creation, was {} characters long, and only 400 or less is allowed",
            index_file.len()
        ));
    }
    if web_index.len() > 400 {
        return Err(format!(
            "Illegal web filename passed in for stub creation, was {} characters long, and only 400 or less is allowed",
            web_index.len()
        ));
    }
    let stub_length = index_file.len() + 1 + web_index.len() + 1 + default_stub::STUB_BASE_LENGTH;
    let mut stub_bytes = Vec::with_capacity(stub_length);
    stub_bytes.extend_from_slice(default_stub::STUB_START_PART);
    stub_bytes.extend_from_slice(web_index);
    stub_bytes.extend_from_slice(default_stub::STUB_WEB_PART);
    stub_bytes.extend_from_slice(index_file);
    stub_bytes.extend_from_slice(default_stub::STUB_LENGTH_PART);
    stub_bytes.extend_from_slice(stub_length.to_string().as_bytes());
    stub_bytes.extend_from_slice(default_stub::STUB_END_PART);
    Ok(stub_bytes)
}

/// The current time as a phar timestamp.
pub(crate) fn read_current_timestamp() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed_time| elapsed_time.as_secs() as u32)
}

/// php-src's `phar_get_or_create_entry_data()` for a write: the entry,
/// made when missing (with the folders above it). Returns its name.
pub(crate) fn prepare_entry_for_write(
    native_context: &mut dyn NativeContext,
    shared_archive: &SharedArchive,
    entry_path: &[u8],
    is_truncated: bool,
    allow_directory: bool,
    check_security: bool,
) -> Result<Vec<u8>, String> {
    let file_text = shared_archive.borrow().describe_file_path();
    let mut entry_path = entry_path.to_vec();
    let is_directory = allow_directory && entry_path.last() == Some(&b'/');
    if is_directory {
        entry_path.pop();
    }
    if is_readonly_setting(native_context) && !shared_archive.borrow().is_data {
        return Err(format!(
            "phar error: file \"{}\" in phar \"{}\" cannot be opened for writing, disabled by ini setting",
            describe_bytes(&entry_path),
            file_text
        ));
    }
    if entry_path.is_empty() {
        return Err(format!(
            "phar error: file \"\" in phar \"{file_text}\" must not be empty"
        ));
    }
    if check_security && is_magic_phar_path(&entry_path) {
        return Err(
            "phar error: cannot directly access magic \".phar\" directory or files within it"
                .to_string(),
        );
    }
    let (check_result, checked_path) = check_entry_path(&entry_path);
    if let PathCheckResult::PathInvalid(error_text) = check_result {
        return Err(format!(
            "phar error: invalid path \"{}\" contains {error_text}",
            describe_bytes(&entry_path)
        ));
    }
    let entry_path = checked_path;
    let mut archive_data = shared_archive.borrow_mut();
    if let Some(phar_entry) = archive_data.manifest.find_entry_mut(&entry_path)
        && !phar_entry.is_deleted
    {
        if phar_entry.is_directory && !allow_directory {
            return Err(format!(
                "phar error: path \"{}\" is a directory",
                describe_bytes(&entry_path)
            ));
        }
        if is_truncated {
            phar_entry.changed_content = Some(Rc::new(Vec::new()));
            phar_entry.uncompressed_size = 0;
            phar_entry.compressed_size = 0;
            phar_entry.is_modified = true;
        }
        phar_entry.link_target = None;
        return Ok(entry_path);
    }
    let inode_number = archive_data.compute_inode_number(&entry_path);
    let new_entry = PharEntry {
        entry_name: entry_path.clone(),
        entry_timestamp: read_current_timestamp(),
        entry_flags: if is_directory {
            crate::phar_archive::DEFAULT_DIRECTORY_PERMISSION
        } else {
            DEFAULT_FILE_PERMISSION
        },
        changed_content: Some(Rc::new(Vec::new())),
        inode_number,
        is_directory,
        is_crc_checked: true,
        is_modified: true,
        ..PharEntry::default()
    };
    archive_data.add_virtual_directories(&entry_path);
    archive_data.manifest.insert_entry(new_entry);
    archive_data.is_modified = true;
    Ok(entry_path)
}

/// Stores new contents of an entry (what a stream opened for writing
/// wrote).
pub(crate) fn store_entry_content(
    shared_archive: &SharedArchive,
    entry_name: &[u8],
    content_bytes: Vec<u8>,
) {
    let mut archive_data = shared_archive.borrow_mut();
    archive_data.is_modified = true;
    if let Some(phar_entry) = archive_data.manifest.find_entry_mut(entry_name) {
        phar_entry.uncompressed_size = content_bytes.len() as u32;
        phar_entry.compressed_size = content_bytes.len() as u32;
        phar_entry.changed_content = Some(Rc::new(content_bytes));
        phar_entry.is_modified = true;
        phar_entry.is_crc_checked = true;
        phar_entry.entry_timestamp = read_current_timestamp();
    }
}

/// A PHP value serialized (`serialize()`), for metadata.
pub(crate) fn serialize_metadata(
    native_context: &mut dyn NativeContext,
    metadata_value: &PhpValue,
) -> Option<Vec<u8>> {
    match native_context.call_value(&PhpValue::from("serialize"), vec![metadata_value.clone()]) {
        Ok(PhpValue::String(serialized_text)) => Some(serialized_text.get_byte_slice().to_vec()),
        _ => None,
    }
}

/// php-src's `phar_flush_ex()` for a `.phar` file: the stub, the manifest,
/// the contents (compressed as each entry's flags say) and the signature
/// written out, and the archive read back from what was written.
pub(crate) fn flush_archive(
    native_context: &mut dyn NativeContext,
    shared_archive: &SharedArchive,
    user_stub: Option<&[u8]>,
) -> Result<(), String> {
    let (is_zip, is_tar, entry_count) = {
        let archive_data = shared_archive.borrow();
        (
            archive_data.is_zip,
            archive_data.is_tar,
            archive_data.manifest.count_entry_items(),
        )
    };
    if entry_count == 0 && user_stub.is_none() {
        return Ok(());
    }
    if is_zip || is_tar {
        return Err(format!(
            "phar error: writing {}-based phar \"{}\" is not supported yet",
            if is_zip { "zip" } else { "tar" },
            shared_archive.borrow().describe_file_path()
        ));
    }
    if is_readonly_setting(native_context) {
        return Ok(());
    }
    let file_text = shared_archive.borrow().describe_file_path();
    // The metadata of the archive and of each entry, serialized.
    let archive_metadata = {
        let (metadata_bytes, metadata_value) = {
            let archive_data = shared_archive.borrow();
            (
                archive_data.metadata_bytes.clone(),
                archive_data.metadata_value.clone(),
            )
        };
        match (metadata_bytes, metadata_value) {
            (Some(metadata_bytes), _) => Some(metadata_bytes),
            (None, Some(metadata_value)) => serialize_metadata(native_context, &metadata_value),
            (None, None) => None,
        }
    };
    let pending_values: Vec<(Vec<u8>, PhpValue)> = shared_archive
        .borrow()
        .manifest
        .iterate_entry_items()
        .filter(|phar_entry| phar_entry.metadata_bytes.is_none())
        .filter_map(|phar_entry| {
            phar_entry
                .metadata_value
                .clone()
                .map(|metadata_value| (phar_entry.entry_name.clone(), metadata_value))
        })
        .collect();
    for (entry_name, metadata_value) in pending_values {
        let serialized_bytes = serialize_metadata(native_context, &metadata_value);
        if let Some(phar_entry) = shared_archive
            .borrow_mut()
            .manifest
            .find_entry_mut(&entry_name)
        {
            phar_entry.metadata_bytes = serialized_bytes;
        }
    }
    let mut new_bytes = match user_stub {
        Some(user_stub) => {
            let lower_stub = user_stub.to_ascii_lowercase();
            let Some(halt_index) = find_bytes(&lower_stub, b"__halt_compiler();") else {
                return Err(format!(
                    "illegal stub for phar \"{file_text}\" (__HALT_COMPILER(); is missing)"
                ));
            };
            let mut stub_bytes = user_stub[..halt_index + 18].to_vec();
            stub_bytes.extend_from_slice(b" ?>\r\n");
            stub_bytes
        }
        None => {
            let archive_data = shared_archive.borrow();
            if archive_data.halt_offset > 0 && !archive_data.is_brand_new {
                archive_data.archive_bytes[..archive_data
                    .halt_offset
                    .min(archive_data.archive_bytes.len())]
                    .to_vec()
            } else {
                drop(archive_data);
                create_default_stub(None, None)?
            }
        }
    };
    let halt_offset = new_bytes.len();
    // Each kept entry's stored bytes, compressed as its flags say.
    let entry_name_items: Vec<Vec<u8>> = {
        let mut archive_data = shared_archive.borrow_mut();
        let deleted_items: Vec<Vec<u8>> = archive_data
            .manifest
            .iterate_entry_items()
            .filter(|phar_entry| phar_entry.is_deleted)
            .map(|phar_entry| phar_entry.entry_name.clone())
            .collect();
        for deleted_name in deleted_items {
            archive_data.manifest.remove_entry(&deleted_name);
        }
        archive_data.virtual_directory_set.clear();
        archive_data
            .manifest
            .iterate_entry_items()
            .map(|phar_entry| phar_entry.entry_name.clone())
            .collect()
    };
    let mut global_flags = 0;
    let mut has_directories = false;
    let mut stored_items: Vec<Vec<u8>> = Vec::with_capacity(entry_name_items.len());
    for entry_name in &entry_name_items {
        let (is_directory, is_modified, entry_flags, stored_range) = {
            let mut archive_data = shared_archive.borrow_mut();
            archive_data.add_virtual_directories(entry_name);
            let phar_entry = archive_data
                .manifest
                .find_entry(entry_name)
                .expect("the entry was just listed");
            (
                phar_entry.is_directory,
                phar_entry.is_modified || phar_entry.changed_content.is_some(),
                phar_entry.entry_flags,
                phar_entry.content_offset
                    ..phar_entry.content_offset + phar_entry.compressed_size as usize,
            )
        };
        has_directories |= is_directory;
        if is_directory {
            stored_items.push(Vec::new());
            continue;
        }
        let compression_flag = entry_flags & ENTRY_COMPRESSION_MASK;
        if !is_modified {
            let archive_bytes = shared_archive.borrow().archive_bytes.clone();
            stored_items.push(archive_bytes.get(stored_range).unwrap_or_default().to_vec());
            global_flags |= compression_flag;
            continue;
        }
        let content_bytes = read_entry_content(shared_archive, entry_name)?;
        let crc_value = compute_crc32(&content_bytes);
        let stored_bytes = match compression_flag {
            ENTRY_COMPRESSED_GZ => deflate_bytes(&content_bytes, RAW_WINDOW).ok_or_else(|| {
                format!(
                    "unable to gzip compress file \"{}\" to new phar \"{file_text}\"",
                    describe_bytes(entry_name)
                )
            })?,
            ENTRY_COMPRESSED_BZ2 => {
                return Err(format!(
                    "unable to bzip2 compress file \"{}\" to new phar \"{file_text}\"",
                    describe_bytes(entry_name)
                ));
            }
            _ => content_bytes.to_vec(),
        };
        global_flags |= compression_flag;
        let mut archive_data = shared_archive.borrow_mut();
        let phar_entry = archive_data
            .manifest
            .find_entry_mut(entry_name)
            .expect("the entry was just listed");
        phar_entry.crc_checksum = crc_value;
        phar_entry.is_crc_checked = true;
        phar_entry.uncompressed_size = content_bytes.len() as u32;
        phar_entry.compressed_size = stored_bytes.len() as u32;
        stored_items.push(stored_bytes);
    }
    global_flags |= HEADER_SIGNATURE_FLAG;
    let mut manifest_entry_bytes = Vec::new();
    let write_time = read_current_timestamp();
    {
        let archive_data = shared_archive.borrow();
        for entry_name in &entry_name_items {
            let phar_entry = archive_data
                .manifest
                .find_entry(entry_name)
                .expect("the entry was just listed");
            let name_length = phar_entry.entry_name.len() + usize::from(phar_entry.is_directory);
            manifest_entry_bytes.extend_from_slice(&(name_length as u32).to_le_bytes());
            manifest_entry_bytes.extend_from_slice(&phar_entry.entry_name);
            if phar_entry.is_directory {
                manifest_entry_bytes.push(b'/');
            }
            for field_value in [
                phar_entry.uncompressed_size,
                write_time,
                phar_entry.compressed_size,
                phar_entry.crc_checksum,
                phar_entry.entry_flags,
            ] {
                manifest_entry_bytes.extend_from_slice(&field_value.to_le_bytes());
            }
            let metadata_bytes = phar_entry.metadata_bytes.as_deref().unwrap_or_default();
            manifest_entry_bytes.extend_from_slice(&(metadata_bytes.len() as u32).to_le_bytes());
            manifest_entry_bytes.extend_from_slice(metadata_bytes);
        }
    }
    let (alias_bytes, signature_flags) = {
        let archive_data = shared_archive.borrow();
        let alias_bytes = if archive_data.is_temporary_alias {
            Vec::new()
        } else {
            archive_data.alias_name.clone()
        };
        let signature_flags = match archive_data.signature_flags {
            0 => SIGNATURE_SHA256,
            signature_flags => signature_flags,
        };
        (alias_bytes, signature_flags)
    };
    let metadata_bytes = archive_metadata.unwrap_or_default();
    let mut manifest_length =
        manifest_entry_bytes.len() + alias_bytes.len() + 18 + metadata_bytes.len();
    // php-src's bug #65028: a manifest length starting with a line end
    // gets a padding byte.
    let first_byte = (manifest_length as u32).to_le_bytes()[0];
    let has_padding = first_byte == b'\r' || first_byte == b'\n';
    if has_padding {
        manifest_length += 1;
    }
    new_bytes.extend_from_slice(&(manifest_length as u32).to_le_bytes());
    new_bytes.extend_from_slice(&(entry_name_items.len() as u32).to_le_bytes());
    let version_number = if has_directories {
        API_VERSION_NUMBER
    } else {
        API_VERSION_WITHOUT_DIRECTORIES
    };
    new_bytes.push(((version_number >> 8) & 0xFF) as u8);
    new_bytes.push((version_number & 0xF0) as u8);
    new_bytes.extend_from_slice(&global_flags.to_le_bytes());
    new_bytes.extend_from_slice(&(alias_bytes.len() as u32).to_le_bytes());
    new_bytes.extend_from_slice(&alias_bytes);
    new_bytes.extend_from_slice(&(metadata_bytes.len() as u32).to_le_bytes());
    new_bytes.extend_from_slice(&metadata_bytes);
    new_bytes.extend_from_slice(&manifest_entry_bytes);
    if has_padding {
        new_bytes.push(first_byte);
    }
    let mut content_offset_items = Vec::with_capacity(stored_items.len());
    for stored_bytes in &stored_items {
        content_offset_items.push(new_bytes.len());
        new_bytes.extend_from_slice(stored_bytes);
    }
    if matches!(
        signature_flags,
        SIGNATURE_OPENSSL | SIGNATURE_OPENSSL_SHA256 | SIGNATURE_OPENSSL_SHA512
    ) {
        return Err(format!(
            "phar error: unable to write signature: unable to write phar \"{file_text}\" with requested openssl signature"
        ));
    }
    let digest_bytes = compute_signature_digest(signature_flags, &new_bytes);
    new_bytes.extend_from_slice(&digest_bytes);
    new_bytes.extend_from_slice(&signature_flags.to_le_bytes());
    new_bytes.extend_from_slice(b"GBMB");
    let (is_buffering, is_gzipped, file_path) = {
        let archive_data = shared_archive.borrow();
        (
            archive_data.is_buffering,
            archive_data.archive_flags & FILE_COMPRESSED_GZ != 0,
            archive_data.file_path.clone(),
        )
    };
    if !is_buffering {
        let written_bytes = if is_gzipped {
            deflate_bytes(&new_bytes, GZIP_WRITE_WINDOW).unwrap_or_default()
        } else {
            new_bytes.clone()
        };
        let write_result = native_context.get_file_access().write_file_bytes(
            Path::new(OsStr::from_bytes(&file_path)),
            &written_bytes,
            FileWriteMode::ReplaceContent,
        );
        nphp_ext_api::php_stream::consume_stream_id();
        if let Err(write_error) = write_result {
            native_context.report_warning(&format!(
                "phar error: unable to open new phar \"{file_text}\" for writing: {}",
                nphp_ext_api::php_stream::describe_io_error(write_error.get_io_error())
            ));
            return Err(format!(
                "unable to open new phar \"{file_text}\" for writing"
            ));
        }
    }
    let mut archive_data = shared_archive.borrow_mut();
    for (entry_name, content_offset) in entry_name_items.iter().zip(content_offset_items) {
        if let Some(phar_entry) = archive_data.manifest.find_entry_mut(entry_name) {
            phar_entry.content_offset = content_offset;
            phar_entry.is_modified = false;
            phar_entry.changed_content = None;
        }
    }
    archive_data.archive_bytes = Rc::new(new_bytes);
    archive_data.halt_offset = halt_offset;
    archive_data.is_brand_new = false;
    archive_data.is_modified = false;
    archive_data.changed_stub = None;
    archive_data.archive_flags = (archive_data.archive_flags
        & !(ENTRY_COMPRESSION_MASK | HEADER_SIGNATURE_FLAG))
        | global_flags;
    archive_data.signature_flags = signature_flags;
    archive_data.signature_text = Some(convert_to_hex(&digest_bytes));
    if archive_data.metadata_bytes.is_none() && !metadata_bytes.is_empty() {
        archive_data.metadata_bytes = Some(metadata_bytes);
    }
    Ok(())
}
