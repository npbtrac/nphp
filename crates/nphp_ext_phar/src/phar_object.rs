//! `Phar`, `PharData` and `PharFileInfo`, ported from php-src's
//! `ext/phar/phar_object.c`.
//!
//! As in php-src, a `Phar` is a `RecursiveDirectoryIterator` over its own
//! `phar://` URL and a `PharFileInfo` an `SplFileInfo` of an entry's URL:
//! their constructors call the parent constructors, so SPL's object data
//! serves the inherited methods. The archive (or entry) an object stands
//! for is kept beside it, by object id (php-src's `phar_archive_object`
//! and `phar_entry_object`).

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, FileKind, FileWriteMode, FunctionTarget, NativeContext, NativeContextShortcut,
    NativeError, NativeHandler, NativeResult, ObjectHandle, PhpArray, PhpString, PhpValue,
    make_string_value,
};

use crate::phar_archive::{
    API_VERSION_TEXT, ENTRY_COMPRESSED_BZ2, ENTRY_COMPRESSED_GZ, ENTRY_COMPRESSION_MASK,
    ENTRY_PERMISSION_MASK, FILE_COMPRESSED_BZ2, FILE_COMPRESSED_GZ, SIGNATURE_MD5,
    SIGNATURE_OPENSSL, SIGNATURE_OPENSSL_SHA256, SIGNATURE_OPENSSL_SHA512, SIGNATURE_SHA1,
    SIGNATURE_SHA256, SIGNATURE_SHA512, SharedArchive, describe_bytes, is_readonly_setting,
    open_archive_file, read_archive_stub, read_entry_content, read_phar_registry,
};
use crate::phar_path::{
    ExtensionDetection, detect_archive_extension, is_magic_phar_path, is_valid_alias,
    split_archive_name,
};
use crate::phar_wrapper::{make_opened_path, open_or_create_archive, remove_archive_entry};
use crate::phar_write::{
    create_default_stub, flush_archive, prepare_entry_for_write, store_entry_content,
};

/// `PHAR_FORMAT_PHAR`, `_TAR` and `_ZIP`.
const FORMAT_PHAR: i64 = 1;
const FORMAT_TAR: i64 = 2;
const FORMAT_ZIP: i64 = 3;

macro_rules! define_archive_methods {
    ($($method_name:literal => $method_handler:path),* $(,)?) => {
        pub(crate) const PHAR_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
            $(("Phar", $method_name, $method_handler),)*
            $(("PharData", $method_name, $method_handler),)*
            ("PharFileInfo", "__construct", run_info_construct),
            ("PharFileInfo", "__destruct", run_info_destruct),
            ("PharFileInfo", "getCompressedSize", run_info_get_compressed_size),
            ("PharFileInfo", "getCRC32", run_info_get_crc32),
            ("PharFileInfo", "getContent", run_info_get_content),
            ("PharFileInfo", "getMetadata", run_info_get_metadata),
            ("PharFileInfo", "hasMetadata", run_info_has_metadata),
            ("PharFileInfo", "setMetadata", run_info_set_metadata),
            ("PharFileInfo", "delMetadata", run_info_del_metadata),
            ("PharFileInfo", "getPharFlags", run_info_get_phar_flags),
            ("PharFileInfo", "isCompressed", run_info_is_compressed),
            ("PharFileInfo", "isCRCChecked", run_info_is_crc_checked),
            ("PharFileInfo", "chmod", run_info_chmod),
            ("PharFileInfo", "compress", run_info_compress),
            ("PharFileInfo", "decompress", run_info_decompress),
        ];
    };
}

define_archive_methods! {
    "__construct" => run_archive_construct,
    "__destruct" => run_archive_destruct,
    "apiVersion" => run_api_version,
    "canCompress" => run_can_compress,
    "canWrite" => run_can_write,
    "createDefaultStub" => run_create_default_stub,
    "getSupportedCompression" => run_get_supported_compression,
    "getSupportedSignatures" => run_get_supported_signatures,
    "interceptFileFuncs" => run_intercept_file_funcs,
    "isValidPharFilename" => run_is_valid_phar_filename,
    "loadPhar" => run_load_phar,
    "mapPhar" => run_map_phar,
    "running" => run_running,
    "mungServer" => run_mung_server,
    "unlinkArchive" => run_unlink_archive,
    "getAlias" => run_get_alias,
    "getPath" => run_get_path,
    "getSignature" => run_get_signature,
    "getStub" => run_get_stub,
    "getVersion" => run_get_version,
    "count" => run_count,
    "offsetExists" => run_offset_exists,
    "offsetGet" => run_offset_get,
    "offsetSet" => run_offset_set,
    "offsetUnset" => run_offset_unset,
    "addFromString" => run_add_from_string,
    "addFile" => run_add_file,
    "addEmptyDir" => run_add_empty_dir,
    "buildFromDirectory" => run_build_from_directory,
    "buildFromIterator" => run_build_from_iterator,
    "setStub" => run_set_stub,
    "setDefaultStub" => run_set_default_stub,
    "setAlias" => run_set_alias,
    "setSignatureAlgorithm" => run_set_signature_algorithm,
    "startBuffering" => run_start_buffering,
    "stopBuffering" => run_stop_buffering,
    "isBuffering" => run_is_buffering,
    "getMetadata" => run_get_metadata,
    "setMetadata" => run_set_metadata,
    "hasMetadata" => run_has_metadata,
    "delMetadata" => run_del_metadata,
    "isCompressed" => run_is_compressed,
    "isFileFormat" => run_is_file_format,
    "isWritable" => run_is_writable,
    "getModified" => run_get_modified,
    "delete" => run_delete,
    "extractTo" => run_extract_to,
    "compressFiles" => run_compress_files,
    "decompressFiles" => run_decompress_files,
    "copy" => run_copy,
}

/// What a `Phar`, `PharData` or `PharFileInfo` object stands for.
#[derive(Default)]
pub(crate) struct PharObjectTable {
    archive_map: std::collections::HashMap<u32, SharedArchive>,
    /// An entry object's archive, entry name, and whether the entry is a
    /// folder that only holds entries (php-src's `is_temp_dir`).
    entry_map: std::collections::HashMap<u32, (SharedArchive, Vec<u8>, bool)>,
}

fn read_object_table(native_context: &mut dyn NativeContext) -> &mut PharObjectTable {
    native_context
        .get_extension_state()
        .get_state::<PharObjectTable>()
}

fn throw_error(class_name: &str, error_message: impl Into<String>) -> NativeError {
    NativeError::create_throw(class_name, error_message)
}

fn read_this_handle(native_context: &mut dyn NativeContext) -> Result<ObjectHandle, NativeError> {
    native_context
        .get_this_object()
        .ok_or_else(|| throw_error("Error", "Object not initialized"))
}

/// `PHAR_ARCHIVE_OBJECT()`: `$this`'s archive.
fn read_this_archive(native_context: &mut dyn NativeContext) -> Result<SharedArchive, NativeError> {
    let this_object = read_this_handle(native_context)?;
    read_object_table(native_context)
        .archive_map
        .get(&this_object.get_object_id())
        .cloned()
        .ok_or_else(|| {
            throw_error(
                "BadMethodCallException",
                "Cannot call method on an uninitialized Phar object",
            )
        })
}

/// `PHAR_ENTRY_OBJECT()`: `$this`'s entry.
fn read_this_entry(
    native_context: &mut dyn NativeContext,
) -> Result<(SharedArchive, Vec<u8>, bool), NativeError> {
    let this_object = read_this_handle(native_context)?;
    read_object_table(native_context)
        .entry_map
        .get(&this_object.get_object_id())
        .cloned()
        .ok_or_else(|| {
            throw_error(
                "BadMethodCallException",
                "Cannot call method on an uninitialized PharFileInfo object",
            )
        })
}

/// The object's archive is forgotten with it (its id may be reused).
fn run_archive_destruct(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = read_this_handle(native_context)?;
    read_object_table(native_context)
        .archive_map
        .remove(&this_object.get_object_id());
    Ok(PhpValue::Null)
}

fn run_info_destruct(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = read_this_handle(native_context)?;
    read_object_table(native_context)
        .entry_map
        .remove(&this_object.get_object_id());
    Ok(PhpValue::Null)
}

fn make_bytes_value(byte_slice: &[u8]) -> PhpValue {
    make_string_value(byte_slice)
}

fn read_optional_bytes(
    native_context: &dyn NativeContext,
    parameter_index: usize,
) -> Option<Vec<u8>> {
    native_context
        .read_optional_string_argument(parameter_index)
        .map(|argument_text| argument_text.get_byte_slice().to_vec())
}

/// `Phar::__construct()` and `PharData::__construct()`.
fn run_archive_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = read_this_handle(native_context)?;
    let is_data = native_context.is_instance_of(&this_object, "PharData");
    let file_name = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    let iterator_flags = native_context.read_int_argument(1);
    let alias_name = read_optional_bytes(native_context, 2);
    let archive_format = if is_data && native_context.get_argument_count() > 3 {
        native_context.read_int_argument(3)
    } else {
        0
    };
    if read_object_table(native_context)
        .archive_map
        .contains_key(&this_object.get_object_id())
    {
        return Err(throw_error(
            "BadMethodCallException",
            "Cannot call constructor twice",
        ));
    }
    let (archive_name, entry_path) =
        match split_archive_name(native_context, &file_name, u8::from(!is_data), 2) {
            Ok(split_url) => (split_url.archive_name, Some(split_url.entry_path)),
            Err(_) => (file_name.clone(), None),
        };
    let shared_archive = match open_or_create_archive(
        native_context,
        &archive_name,
        alias_name.as_deref(),
        is_data,
        true,
    ) {
        Ok(shared_archive) => shared_archive,
        Err(error_message) => {
            return Err(throw_error(
                "UnexpectedValueException",
                error_message.unwrap_or_else(|| "Phar creation or opening failed".to_string()),
            ));
        }
    };
    {
        let mut archive_data = shared_archive.borrow_mut();
        if is_data
            && archive_data.is_tar
            && archive_data.is_brand_new
            && archive_format == FORMAT_ZIP
        {
            archive_data.is_zip = true;
            archive_data.is_tar = false;
        }
        if is_data != archive_data.is_data {
            return Err(throw_error(
                "UnexpectedValueException",
                if is_data {
                    "PharData class can only be used for non-executable tar and zip archives"
                } else {
                    "Phar class can only be used for executable tar and zip archives"
                },
            ));
        }
    }
    read_object_table(native_context)
        .archive_map
        .insert(this_object.get_object_id(), shared_archive.clone());
    let mut iterator_path = b"phar://".to_vec();
    iterator_path.extend_from_slice(&shared_archive.borrow().file_path);
    if let Some(entry_path) = entry_path.filter(|entry_path| entry_path.as_slice() != b"/") {
        iterator_path.extend_from_slice(&entry_path);
    }
    let parent_target = FunctionTarget::ClassMethod {
        class_name: PhpString::from("RecursiveDirectoryIterator"),
        method_name: PhpString::from("__construct"),
    };
    let argument_array = PhpArray::create_list(vec![
        make_bytes_value(&iterator_path),
        PhpValue::Int(iterator_flags),
    ]);
    native_context.get_engine_inspector().call_function_target(
        &parent_target,
        Some(this_object.clone()),
        &argument_array,
    )?;
    native_context.call_method(
        &this_object,
        "setInfoClass",
        vec![PhpValue::from("PharFileInfo")],
    )?;
    Ok(PhpValue::Null)
}

fn run_api_version(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::from(API_VERSION_TEXT))
}

fn run_can_compress(native_context: &mut dyn NativeContext) -> NativeResult {
    let compression_method = native_context.read_int_argument(0);
    Ok(PhpValue::Bool(
        compression_method != i64::from(ENTRY_COMPRESSED_BZ2),
    ))
}

fn run_can_write(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(!is_readonly_setting(native_context)))
}

fn run_create_default_stub(native_context: &mut dyn NativeContext) -> NativeResult {
    let index_file = read_optional_bytes(native_context, 0);
    let web_index = read_optional_bytes(native_context, 1);
    match create_default_stub(index_file.as_deref(), web_index.as_deref()) {
        Ok(stub_bytes) => Ok(make_bytes_value(&stub_bytes)),
        Err(error_message) => Err(throw_error("UnexpectedValueException", error_message)),
    }
}

fn run_get_supported_compression(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Array(PhpArray::create_list(vec![
        PhpValue::from("GZ"),
    ])))
}

fn run_get_supported_signatures(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Array(PhpArray::create_list(vec![
        PhpValue::from("MD5"),
        PhpValue::from("SHA-1"),
        PhpValue::from("SHA-256"),
        PhpValue::from("SHA-512"),
    ])))
}

fn run_intercept_file_funcs(native_context: &mut dyn NativeContext) -> NativeResult {
    read_phar_registry(native_context).is_intercepted = true;
    Ok(PhpValue::Null)
}

fn run_is_valid_phar_filename(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_name = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    let is_executable = native_context.read_bool_argument(1);
    Ok(PhpValue::Bool(matches!(
        detect_archive_extension(native_context, &file_name, u8::from(is_executable), 2, true),
        ExtensionDetection::FoundExtension(..)
    )))
}

fn run_load_phar(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_name = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    let alias_name = read_optional_bytes(native_context, 1);
    match open_archive_file(native_context, &file_name, alias_name.as_deref(), true) {
        Ok(_) => Ok(PhpValue::Bool(true)),
        Err(Some(error_message)) => Err(throw_error("PharException", error_message)),
        Err(None) => Ok(PhpValue::Bool(false)),
    }
}

/// `Phar::mapPhar()`: php-src's `phar_open_executed_filename()`.
fn run_map_phar(native_context: &mut dyn NativeContext) -> NativeResult {
    let alias_name = read_optional_bytes(native_context, 0);
    let Some(executing_file) = native_context.get_executing_file() else {
        return Err(throw_error(
            "PharException",
            "cannot initialize a phar outside of PHP execution",
        ));
    };
    let executing_file = executing_file.into_bytes();
    if let Ok(Some(_)) = crate::phar_archive::find_parsed_archive(
        native_context,
        &executing_file,
        alias_name.as_deref(),
        false,
    ) {
        return Ok(PhpValue::Bool(true));
    }
    let Some((real_path, file_bytes)) =
        crate::phar_archive::read_archive_file(native_context, &executing_file)
    else {
        return Err(throw_error(
            "PharException",
            format!(
                "unable to open phar for reading \"{}\"",
                describe_bytes(&executing_file)
            ),
        ));
    };
    if crate::phar_path::find_bytes(&file_bytes.to_ascii_lowercase(), b"__halt_compiler").is_none()
    {
        return Err(throw_error(
            "PharException",
            "__HALT_COMPILER(); must be declared in a phar",
        ));
    }
    match crate::phar_archive::parse_archive_bytes(
        native_context,
        file_bytes,
        &real_path,
        alias_name.as_deref(),
    ) {
        Ok(_) => Ok(PhpValue::Bool(true)),
        Err(error_message) => Err(throw_error("PharException", error_message)),
    }
}

fn run_running(native_context: &mut dyn NativeContext) -> NativeResult {
    let returns_url = native_context.read_bool_argument(0);
    let Some(executing_file) = native_context.get_executing_file() else {
        return Ok(PhpValue::from(""));
    };
    let executing_file = executing_file.into_bytes();
    if executing_file.len() >= 7
        && executing_file[..7].eq_ignore_ascii_case(b"phar://")
        && let Ok(split_url) = split_archive_name(native_context, &executing_file, 2, 0)
    {
        if returns_url {
            let url_length = (split_url.archive_name.len() + 7).min(executing_file.len());
            return Ok(make_bytes_value(&executing_file[..url_length]));
        }
        return Ok(make_bytes_value(&split_url.archive_name));
    }
    Ok(PhpValue::from(""))
}

fn run_mung_server(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Null)
}

/// `Phar::unlinkArchive()`.
fn run_unlink_archive(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_name = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    if file_name.is_empty() {
        return Err(throw_error("PharException", "Unknown phar archive \"\""));
    }
    let shared_archive = match open_archive_file(native_context, &file_name, None, true) {
        Ok(shared_archive) => shared_archive,
        Err(error_message) => {
            return Err(throw_error(
                "PharException",
                match error_message {
                    Some(error_message) => format!(
                        "Unknown phar archive \"{}\": {error_message}",
                        describe_bytes(&file_name)
                    ),
                    None => format!("Unknown phar archive \"{}\"", describe_bytes(&file_name)),
                },
            ));
        }
    };
    let (archive_path, alias_name) = {
        let archive_data = shared_archive.borrow();
        (
            archive_data.file_path.clone(),
            archive_data.alias_name.clone(),
        )
    };
    let _ = native_context
        .get_file_access()
        .remove_file(Path::new(OsStr::from_bytes(&archive_path)));
    let phar_registry = read_phar_registry(native_context);
    phar_registry.remove_alias(&alias_name);
    phar_registry.remove_archive(&archive_path);
    Ok(PhpValue::Bool(true))
}

fn run_get_alias(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let alias_name = shared_archive.borrow().alias_name.clone();
    Ok(make_bytes_value(&alias_name))
}

fn run_get_path(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let file_path = shared_archive.borrow().file_path.clone();
    Ok(make_bytes_value(&file_path))
}

fn run_get_signature(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let archive_data = shared_archive.borrow();
    let Some(signature_text) = &archive_data.signature_text else {
        return Ok(PhpValue::Bool(false));
    };
    let type_name = match archive_data.signature_flags {
        SIGNATURE_MD5 => "MD5".to_string(),
        SIGNATURE_SHA1 => "SHA-1".to_string(),
        SIGNATURE_SHA256 => "SHA-256".to_string(),
        SIGNATURE_SHA512 => "SHA-512".to_string(),
        SIGNATURE_OPENSSL => "OpenSSL".to_string(),
        SIGNATURE_OPENSSL_SHA256 => "OpenSSL_SHA256".to_string(),
        SIGNATURE_OPENSSL_SHA512 => "OpenSSL_SHA512".to_string(),
        other_flags => format!("Unknown ({other_flags})"),
    };
    let mut signature_array = PhpArray::create_empty();
    signature_array.set_value(ArrayKey::from("hash"), make_bytes_value(signature_text));
    signature_array.set_value(
        ArrayKey::from("hash_type"),
        PhpValue::from(type_name.as_str()),
    );
    Ok(PhpValue::Array(signature_array))
}

fn run_get_stub(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    match read_archive_stub(&shared_archive) {
        Ok(stub_bytes) => Ok(make_bytes_value(&stub_bytes)),
        Err(_) => Err(throw_error("RuntimeException", "Unable to read stub")),
    }
}

fn run_get_version(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let version_text = shared_archive.borrow().version_text.clone();
    Ok(PhpValue::from(version_text.as_str()))
}

fn run_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let entry_count = shared_archive.borrow().manifest.count_entry_items();
    Ok(PhpValue::Int(entry_count as i64))
}

fn run_offset_exists(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let entry_name = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    let archive_data = shared_archive.borrow();
    if let Some(phar_entry) = archive_data.manifest.find_entry(&entry_name) {
        if phar_entry.is_deleted {
            return Ok(PhpValue::Bool(false));
        }
        return Ok(PhpValue::Bool(!is_magic_phar_path(&entry_name)));
    }
    Ok(PhpValue::Bool(
        archive_data.virtual_directory_set.contains(&entry_name),
    ))
}

fn run_offset_get(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let entry_name = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    let (archive_path, entry_result) = {
        let archive_data = shared_archive.borrow();
        let entry_result = find_entry_or_directory(&archive_data, &entry_name);
        (archive_data.file_path.clone(), entry_result)
    };
    if let Err(error_message) = entry_result {
        return Err(throw_error(
            "BadMethodCallException",
            format!(
                "Entry {} does not exist{}{}",
                describe_bytes(&entry_name),
                if error_message.is_empty() { "" } else { ", " },
                error_message
            ),
        ));
    }
    if entry_name == b".phar/stub.php" {
        return Err(throw_error(
            "BadMethodCallException",
            format!(
                "Cannot get stub \".phar/stub.php\" directly in phar \"{}\", use getStub",
                describe_bytes(&archive_path)
            ),
        ));
    }
    if entry_name == b".phar/alias.txt" {
        return Err(throw_error(
            "BadMethodCallException",
            format!(
                "Cannot get alias \".phar/alias.txt\" directly in phar \"{}\", use getAlias",
                describe_bytes(&archive_path)
            ),
        ));
    }
    if is_magic_phar_path(&entry_name) {
        return Err(throw_error(
            "BadMethodCallException",
            "Cannot directly get any files or directories in magic \".phar\" directory",
        ));
    }
    let entry_url = make_opened_path(&archive_path, &entry_name);
    let this_object = read_this_handle(native_context)?;
    let info_class = match native_context.call_method(&this_object, "getFileInfo", Vec::new()) {
        Ok(PhpValue::Object(info_object)) => info_object.get_class_name(),
        _ => PhpString::from("PharFileInfo"),
    };
    let info_object = native_context.create_object(
        &info_class.convert_to_lossy_text(),
        vec![make_bytes_value(&entry_url)],
    )?;
    Ok(PhpValue::Object(info_object))
}

/// php-src's `phar_get_entry_info_dir()` with folders allowed: `Err` with
/// php-src's error text (empty when there is none).
fn find_entry_or_directory(
    archive_data: &crate::phar_archive::PharArchive,
    entry_name: &[u8],
) -> Result<bool, String> {
    if entry_name.is_empty() {
        return Err(String::new());
    }
    let (check_result, checked_name) = crate::phar_path::check_entry_path(entry_name);
    if let crate::phar_path::PathCheckResult::PathInvalid(error_text) = check_result {
        return Err(format!(
            "phar error: invalid path \"{}\" contains {error_text}",
            describe_bytes(entry_name)
        ));
    }
    let mut checked_name = checked_name;
    if checked_name.last() == Some(&b'/') {
        if checked_name.len() <= 1 {
            return Err(String::new());
        }
        checked_name.pop();
    }
    match archive_data.manifest.find_entry(&checked_name) {
        Some(phar_entry) if !phar_entry.is_deleted => Ok(phar_entry.is_directory),
        Some(_) => Err(String::new()),
        None if archive_data.virtual_directory_set.contains(&checked_name) => Ok(true),
        None => Err(String::new()),
    }
}

/// php-src's `phar_add_file()`: an entry with these contents, written
/// out unless the archive is buffering.
fn add_archive_file(
    native_context: &mut dyn NativeContext,
    shared_archive: &SharedArchive,
    entry_name: &[u8],
    content_bytes: Vec<u8>,
) -> Result<(), NativeError> {
    if is_magic_phar_path(entry_name) {
        return Err(throw_error(
            "BadMethodCallException",
            "Cannot create any files in magic \".phar\" directory",
        ));
    }
    let stored_name = match prepare_entry_for_write(
        native_context,
        shared_archive,
        entry_name,
        true,
        false,
        true,
    ) {
        Ok(stored_name) => stored_name,
        Err(error_message) => {
            return Err(throw_error(
                "BadMethodCallException",
                format!(
                    "Entry {} does not exist and cannot be created: {error_message}",
                    describe_bytes(entry_name)
                ),
            ));
        }
    };
    store_entry_content(shared_archive, &stored_name, content_bytes);
    flush_unless_buffering(native_context, shared_archive)
}

/// Writes the archive out unless it is buffering; an error is a
/// `PharException`.
fn flush_unless_buffering(
    native_context: &mut dyn NativeContext,
    shared_archive: &SharedArchive,
) -> Result<(), NativeError> {
    if shared_archive.borrow().is_buffering {
        return Ok(());
    }
    flush_archive(native_context, shared_archive, None)
        .map_err(|error_message| throw_error("PharException", error_message))
}

/// The write check most methods start with.
fn check_archive_writable(
    native_context: &mut dyn NativeContext,
    shared_archive: &SharedArchive,
    class_name: &str,
    error_message: &str,
) -> Result<(), NativeError> {
    if is_readonly_setting(native_context) && !shared_archive.borrow().is_data {
        return Err(throw_error(class_name, error_message));
    }
    Ok(())
}

fn run_add_from_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let entry_name = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    let content_bytes = native_context
        .read_string_argument(1)
        .get_byte_slice()
        .to_vec();
    add_archive_file(native_context, &shared_archive, &entry_name, content_bytes)?;
    Ok(PhpValue::Null)
}

/// Reads a file to add (a path, or a URL through its wrapper).
fn read_added_file(native_context: &mut dyn NativeContext, file_name: &[u8]) -> Option<Vec<u8>> {
    if nphp_ext_api::php_stream::has_wrapper_scheme(file_name) {
        let open_flag = nphp_ext_api::php_stream::StreamOpenFlag::default();
        let resource_handle = nphp_ext_api::php_stream::open_stream(
            native_context,
            file_name,
            b"rb",
            open_flag,
            None,
        )
        .ok()??;
        let php_stream =
            nphp_ext_api::php_stream::PhpStream::find_resource_stream(&resource_handle)?;
        let content_bytes = php_stream.read_remaining(native_context, None);
        nphp_ext_api::php_stream::close_stream_resource(native_context, &resource_handle);
        return Some(content_bytes);
    }
    let file_bytes = native_context
        .get_file_access()
        .read_file_bytes(Path::new(OsStr::from_bytes(file_name)))
        .ok();
    nphp_ext_api::php_stream::consume_stream_id();
    file_bytes
}

fn run_add_file(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let file_name = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    let local_name = read_optional_bytes(native_context, 1);
    let entry_name = local_name.unwrap_or_else(|| file_name.clone());
    if is_magic_phar_path(&entry_name) {
        return Err(throw_error(
            "BadMethodCallException",
            "Cannot create any files in magic \".phar\" directory",
        ));
    }
    let Some(content_bytes) = read_added_file(native_context, &file_name) else {
        return Err(throw_error(
            "RuntimeException",
            format!(
                "phar error: unable to open file \"{}\" to add to phar archive",
                describe_bytes(&file_name)
            ),
        ));
    };
    add_archive_file(native_context, &shared_archive, &entry_name, content_bytes)?;
    Ok(PhpValue::Null)
}

fn run_add_empty_dir(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let directory_name = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    if is_magic_phar_path(&directory_name) {
        return Err(throw_error(
            "BadMethodCallException",
            "Cannot create a directory in magic \".phar\" directory",
        ));
    }
    let mut stored_name = directory_name.clone();
    if stored_name.last() != Some(&b'/') {
        stored_name.push(b'/');
    }
    if let Err(error_message) = prepare_entry_for_write(
        native_context,
        &shared_archive,
        &stored_name,
        true,
        true,
        true,
    ) {
        return Err(throw_error(
            "BadMethodCallException",
            format!(
                "Directory {} does not exist and cannot be created: {error_message}",
                describe_bytes(&directory_name)
            ),
        ));
    }
    flush_unless_buffering(native_context, &shared_archive)?;
    Ok(PhpValue::Null)
}

/// The files below a folder on disk, as `RecursiveDirectoryIterator`
/// with `SKIP_DOTS` finds them.
fn collect_directory_files(
    native_context: &mut dyn NativeContext,
    directory_path: &Path,
    file_items: &mut Vec<PathBuf>,
    depth_count: usize,
) {
    if depth_count > 256 {
        return;
    }
    let file_access = native_context.get_file_access();
    let Ok(name_items) = file_access.read_directory_names(directory_path) else {
        return;
    };
    for name_item in name_items {
        let child_path = directory_path.join(OsStr::from_bytes(&name_item));
        match file_access.read_file_metadata(&child_path, true) {
            Ok(file_metadata) if file_metadata.file_kind == FileKind::DirectoryNode => {
                collect_directory_files(native_context, &child_path, file_items, depth_count + 1);
            }
            Ok(_) => file_items.push(child_path),
            Err(_) => {}
        }
    }
}

fn run_build_from_directory(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let directory_name = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    let pattern_text = native_context.read_string_argument(1);
    check_archive_writable(
        native_context,
        &shared_archive,
        "UnexpectedValueException",
        "Cannot write to archive - write operations restricted by INI setting",
    )?;
    let directory_path = PathBuf::from(OsStr::from_bytes(&directory_name));
    if !native_context
        .get_file_access()
        .is_directory_path(&directory_path)
    {
        return Err(throw_error(
            "UnexpectedValueException",
            format!(
                "RecursiveDirectoryIterator::__construct({}): Failed to open directory: No such file or directory",
                describe_bytes(&directory_name)
            ),
        ));
    }
    let mut file_items = Vec::new();
    collect_directory_files(native_context, &directory_path, &mut file_items, 0);
    let mut base_prefix = directory_name.clone();
    if base_prefix.last() != Some(&b'/') {
        base_prefix.push(b'/');
    }
    let mut result_array = PhpArray::create_empty();
    let was_buffering = std::mem::replace(&mut shared_archive.borrow_mut().is_buffering, true);
    for file_path in file_items {
        let path_bytes = file_path.as_os_str().as_bytes().to_vec();
        if !pattern_text.is_empty() {
            let match_value = native_context.call_value(
                &PhpValue::from("preg_match"),
                vec![
                    PhpValue::String(pattern_text.clone()),
                    make_bytes_value(&path_bytes),
                ],
            )?;
            if !matches!(match_value, PhpValue::Int(1)) {
                continue;
            }
        }
        let local_name = path_bytes
            .strip_prefix(base_prefix.as_slice())
            .unwrap_or(&path_bytes)
            .to_vec();
        let Some(content_bytes) = read_added_file(native_context, &path_bytes) else {
            shared_archive.borrow_mut().is_buffering = was_buffering;
            return Err(throw_error(
                "UnexpectedValueException",
                format!(
                    "Iterator RecursiveIteratorIterator returned a file that could not be opened \"{}\"",
                    describe_bytes(&path_bytes)
                ),
            ));
        };
        if let Err(add_error) =
            add_archive_file(native_context, &shared_archive, &local_name, content_bytes)
        {
            shared_archive.borrow_mut().is_buffering = was_buffering;
            return Err(add_error);
        }
        result_array.set_value(
            ArrayKey::String(PhpString::from(local_name.as_slice())),
            make_bytes_value(&path_bytes),
        );
    }
    shared_archive.borrow_mut().is_buffering = was_buffering;
    flush_unless_buffering(native_context, &shared_archive)?;
    Ok(PhpValue::Array(result_array))
}

fn run_build_from_iterator(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let iterator_value = native_context.read_argument(0);
    let base_directory = read_optional_bytes(native_context, 1);
    check_archive_writable(
        native_context,
        &shared_archive,
        "UnexpectedValueException",
        "Cannot write out phar archive, phar is read-only",
    )?;
    let iterator_class = match &iterator_value {
        PhpValue::Object(iterator_object) => {
            iterator_object.get_class_name().convert_to_lossy_text()
        }
        _ => String::new(),
    };
    let PhpValue::Array(item_array) = native_context.call_value(
        &PhpValue::from("iterator_to_array"),
        vec![iterator_value, PhpValue::Bool(true)],
    )?
    else {
        return Ok(PhpValue::Array(PhpArray::create_empty()));
    };
    let mut result_array = PhpArray::create_empty();
    let was_buffering = std::mem::replace(&mut shared_archive.borrow_mut().is_buffering, true);
    let add_result = (|| -> Result<(), NativeError> {
        for (item_key, item_value) in item_array.iterate_entry_items() {
            let item_value = item_value.resolve_reference();
            let (file_name, local_name) = match item_value {
                PhpValue::String(file_name) => {
                    let ArrayKey::String(local_name) = item_key else {
                        return Err(throw_error(
                            "UnexpectedValueException",
                            format!(
                                "Iterator {iterator_class} returned an invalid key (must return a string)"
                            ),
                        ));
                    };
                    (
                        file_name.get_byte_slice().to_vec(),
                        local_name.get_byte_slice().to_vec(),
                    )
                }
                PhpValue::Object(info_object)
                    if native_context.is_instance_of(&info_object, "SplFileInfo") =>
                {
                    let Some(base_directory) = &base_directory else {
                        return Err(throw_error(
                            "BadMethodCallException",
                            format!(
                                "Iterator {iterator_class} returns an SplFileInfo object, so base directory must be specified"
                            ),
                        ));
                    };
                    let path_value =
                        native_context.call_method(&info_object, "getPathname", Vec::new())?;
                    let path_bytes = native_context
                        .convert_to_string(&path_value)?
                        .get_byte_slice()
                        .to_vec();
                    let mut base_prefix = base_directory.clone();
                    if base_prefix.last() != Some(&b'/') {
                        base_prefix.push(b'/');
                    }
                    let Some(local_name) = path_bytes.strip_prefix(base_prefix.as_slice()) else {
                        return Err(throw_error(
                            "UnexpectedValueException",
                            format!(
                                "Iterator {iterator_class} returned a path \"{}\" that is not in the base directory \"{}\"",
                                describe_bytes(&path_bytes),
                                describe_bytes(base_directory)
                            ),
                        ));
                    };
                    (path_bytes.clone(), local_name.to_vec())
                }
                _ => {
                    return Err(throw_error(
                        "UnexpectedValueException",
                        format!(
                            "Iterator {iterator_class} returned an invalid value (must return a string, a stream, or an SplFileInfo object)"
                        ),
                    ));
                }
            };
            let Some(content_bytes) = read_added_file(native_context, &file_name) else {
                return Err(throw_error(
                    "UnexpectedValueException",
                    format!(
                        "Iterator {iterator_class} returned a file that could not be opened \"{}\"",
                        describe_bytes(&file_name)
                    ),
                ));
            };
            add_archive_file(native_context, &shared_archive, &local_name, content_bytes)?;
            result_array.set_value(
                ArrayKey::String(PhpString::from(local_name.as_slice())),
                make_bytes_value(&file_name),
            );
        }
        Ok(())
    })();
    shared_archive.borrow_mut().is_buffering = was_buffering;
    add_result?;
    flush_unless_buffering(native_context, &shared_archive)?;
    Ok(PhpValue::Array(result_array))
}

fn run_set_stub(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    check_archive_writable(
        native_context,
        &shared_archive,
        "UnexpectedValueException",
        "Cannot change stub, phar is read-only",
    )?;
    {
        let archive_data = shared_archive.borrow();
        if archive_data.is_data {
            return Err(throw_error(
                "UnexpectedValueException",
                if archive_data.is_zip {
                    "A Phar stub cannot be set in a plain zip archive"
                } else {
                    "A Phar stub cannot be set in a plain tar archive"
                },
            ));
        }
    }
    let stub_value = native_context.read_argument(0).resolve_reference();
    let stub_bytes = match &stub_value {
        PhpValue::Resource(resource_handle) => {
            let function_name = native_context.get_function_name();
            native_context.report_deprecation(&format!(
                "Calling {function_name}(resource $stub, int $length) is deprecated"
            ));
            let wanted_length = native_context
                .read_optional_int_argument(1)
                .filter(|wanted_length| *wanted_length >= 0)
                .map(|wanted_length| wanted_length as usize);
            let Some(php_stream) =
                nphp_ext_api::php_stream::PhpStream::find_resource_stream(resource_handle)
            else {
                return Err(throw_error(
                    "UnexpectedValueException",
                    "Cannot change stub, unable to read from input stream",
                ));
            };
            php_stream.read_remaining(native_context, wanted_length)
        }
        other_value => native_context
            .convert_to_string(other_value)?
            .get_byte_slice()
            .to_vec(),
    };
    flush_archive(native_context, &shared_archive, Some(&stub_bytes))
        .map_err(|error_message| throw_error("PharException", error_message))?;
    Ok(PhpValue::Bool(true))
}

fn run_set_default_stub(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let index_file = read_optional_bytes(native_context, 0);
    let web_index = read_optional_bytes(native_context, 1);
    {
        let archive_data = shared_archive.borrow();
        if archive_data.is_data {
            return Err(throw_error(
                "UnexpectedValueException",
                if archive_data.is_zip {
                    "A Phar stub cannot be set in a plain zip archive"
                } else {
                    "A Phar stub cannot be set in a plain tar archive"
                },
            ));
        }
    }
    check_archive_writable(
        native_context,
        &shared_archive,
        "UnexpectedValueException",
        "Cannot change stub: phar.readonly=1",
    )?;
    let stub_bytes = create_default_stub(index_file.as_deref(), web_index.as_deref())
        .map_err(|error_message| throw_error("UnexpectedValueException", error_message))?;
    flush_archive(native_context, &shared_archive, Some(&stub_bytes))
        .map_err(|error_message| throw_error("PharException", error_message))?;
    Ok(PhpValue::Bool(true))
}

fn run_set_alias(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let alias_name = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    check_archive_writable(
        native_context,
        &shared_archive,
        "UnexpectedValueException",
        "Cannot write out phar archive, phar is read-only",
    )?;
    {
        let archive_data = shared_archive.borrow();
        if archive_data.is_data {
            return Err(throw_error(
                "UnexpectedValueException",
                if archive_data.is_zip {
                    "A Phar alias cannot be set in a plain zip archive"
                } else {
                    "A Phar alias cannot be set in a plain tar archive"
                },
            ));
        }
        if archive_data.alias_name == alias_name && !archive_data.is_temporary_alias {
            return Ok(PhpValue::Bool(true));
        }
    }
    if let Some(other_archive) = read_phar_registry(native_context).find_alias(&alias_name)
        && !Rc::ptr_eq(&other_archive, &shared_archive)
    {
        let other_path = other_archive.borrow().describe_file_path();
        return Err(throw_error(
            "UnexpectedValueException",
            format!(
                "alias \"{}\" is already used for archive \"{other_path}\" and cannot be used for other archives",
                describe_bytes(&alias_name)
            ),
        ));
    }
    if !is_valid_alias(&alias_name) {
        return Err(throw_error(
            "UnexpectedValueException",
            format!(
                "Invalid alias \"{}\" specified for phar \"{}\"",
                describe_bytes(&alias_name),
                shared_archive.borrow().describe_file_path()
            ),
        ));
    }
    let old_alias = {
        let mut archive_data = shared_archive.borrow_mut();
        archive_data.is_temporary_alias = false;
        std::mem::replace(&mut archive_data.alias_name, alias_name.clone())
    };
    let phar_registry = read_phar_registry(native_context);
    phar_registry.remove_alias(&old_alias);
    phar_registry.set_alias(&alias_name, &shared_archive);
    flush_unless_buffering(native_context, &shared_archive)?;
    Ok(PhpValue::Bool(true))
}

fn run_set_signature_algorithm(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let signature_algorithm = native_context.read_int_argument(0);
    check_archive_writable(
        native_context,
        &shared_archive,
        "UnexpectedValueException",
        "Cannot set signature algorithm, phar is read-only",
    )?;
    let signature_flags = match u32::try_from(signature_algorithm) {
        Ok(
            signature_flags
            @ (SIGNATURE_MD5 | SIGNATURE_SHA1 | SIGNATURE_SHA256 | SIGNATURE_SHA512),
        ) => signature_flags,
        Ok(SIGNATURE_OPENSSL | SIGNATURE_OPENSSL_SHA256 | SIGNATURE_OPENSSL_SHA512) => {
            return Err(throw_error(
                "PharException",
                format!(
                    "phar error: unable to write signature: unable to write phar \"{}\" with requested openssl signature",
                    shared_archive.borrow().describe_file_path()
                ),
            ));
        }
        _ => {
            return Err(throw_error(
                "UnexpectedValueException",
                "Unknown signature algorithm specified",
            ));
        }
    };
    {
        let mut archive_data = shared_archive.borrow_mut();
        archive_data.signature_flags = signature_flags;
        archive_data.is_modified = true;
    }
    flush_archive(native_context, &shared_archive, None)
        .map_err(|error_message| throw_error("PharException", error_message))?;
    Ok(PhpValue::Null)
}

fn run_start_buffering(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    shared_archive.borrow_mut().is_buffering = true;
    Ok(PhpValue::Null)
}

fn run_stop_buffering(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    check_archive_writable(
        native_context,
        &shared_archive,
        "UnexpectedValueException",
        "Cannot write out phar archive, phar is read-only",
    )?;
    shared_archive.borrow_mut().is_buffering = false;
    flush_archive(native_context, &shared_archive, None)
        .map_err(|error_message| throw_error("PharException", error_message))?;
    Ok(PhpValue::Null)
}

fn run_is_buffering(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let is_buffering = shared_archive.borrow().is_buffering;
    Ok(PhpValue::Bool(is_buffering))
}

/// php-src's `phar_metadata_tracker_unserialize_or_copy()`.
fn read_metadata_value(
    native_context: &mut dyn NativeContext,
    metadata_bytes: Option<Vec<u8>>,
    metadata_value: Option<PhpValue>,
    option_value: PhpValue,
) -> NativeResult {
    if let Some(metadata_value) = metadata_value {
        return Ok(metadata_value);
    }
    let Some(metadata_bytes) = metadata_bytes else {
        return Ok(PhpValue::Null);
    };
    native_context.call_value(
        &PhpValue::from("unserialize"),
        vec![make_bytes_value(&metadata_bytes), option_value],
    )
}

fn run_get_metadata(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let option_value = native_context.read_argument(0);
    let (metadata_bytes, metadata_value) = {
        let archive_data = shared_archive.borrow();
        (
            archive_data.metadata_bytes.clone(),
            archive_data.metadata_value.clone(),
        )
    };
    read_metadata_value(native_context, metadata_bytes, metadata_value, option_value)
}

fn run_set_metadata(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let metadata_value = native_context.read_argument(0);
    check_archive_writable(
        native_context,
        &shared_archive,
        "BadMethodCallException",
        "Write operations disabled by the php.ini setting phar.readonly",
    )?;
    {
        let mut archive_data = shared_archive.borrow_mut();
        archive_data.metadata_bytes = None;
        archive_data.metadata_value = Some(metadata_value);
        archive_data.is_modified = true;
    }
    flush_unless_buffering(native_context, &shared_archive)?;
    Ok(PhpValue::Null)
}

fn run_has_metadata(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let archive_data = shared_archive.borrow();
    Ok(PhpValue::Bool(
        archive_data.metadata_bytes.is_some() || archive_data.metadata_value.is_some(),
    ))
}

fn run_del_metadata(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    check_archive_writable(
        native_context,
        &shared_archive,
        "BadMethodCallException",
        "Write operations disabled by the php.ini setting phar.readonly",
    )?;
    let had_metadata = {
        let mut archive_data = shared_archive.borrow_mut();
        let had_metadata =
            archive_data.metadata_bytes.is_some() || archive_data.metadata_value.is_some();
        archive_data.metadata_bytes = None;
        archive_data.metadata_value = None;
        archive_data.is_modified |= had_metadata;
        had_metadata
    };
    if had_metadata {
        flush_unless_buffering(native_context, &shared_archive)?;
    }
    Ok(PhpValue::Bool(true))
}

fn run_is_compressed(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let archive_flags = shared_archive.borrow().archive_flags;
    if archive_flags & FILE_COMPRESSED_GZ != 0 {
        return Ok(PhpValue::Int(i64::from(ENTRY_COMPRESSED_GZ)));
    }
    if archive_flags & FILE_COMPRESSED_BZ2 != 0 {
        return Ok(PhpValue::Int(i64::from(ENTRY_COMPRESSED_BZ2)));
    }
    Ok(PhpValue::Bool(false))
}

fn run_is_file_format(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let archive_format = native_context.read_int_argument(0);
    let archive_data = shared_archive.borrow();
    match archive_format {
        FORMAT_TAR => Ok(PhpValue::Bool(archive_data.is_tar)),
        FORMAT_ZIP => Ok(PhpValue::Bool(archive_data.is_zip)),
        FORMAT_PHAR => Ok(PhpValue::Bool(!archive_data.is_tar && !archive_data.is_zip)),
        _ => Err(throw_error(
            "PharException",
            "Unknown file format specified",
        )),
    }
}

fn run_is_writable(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let (is_writable, is_brand_new, file_path) = {
        let archive_data = shared_archive.borrow();
        (
            archive_data.is_writable
                && (!is_readonly_setting(native_context) || archive_data.is_data),
            archive_data.is_brand_new,
            archive_data.file_path.clone(),
        )
    };
    if !is_writable {
        return Ok(PhpValue::Bool(false));
    }
    match native_context
        .get_file_access()
        .read_file_metadata(Path::new(OsStr::from_bytes(&file_path)), true)
    {
        Ok(file_metadata) => Ok(PhpValue::Bool(file_metadata.file_mode & 0o222 != 0)),
        Err(_) => Ok(PhpValue::Bool(is_brand_new)),
    }
}

fn run_get_modified(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let is_modified = shared_archive.borrow().is_modified;
    Ok(PhpValue::Bool(is_modified))
}

fn run_delete(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let entry_name = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    check_archive_writable(
        native_context,
        &shared_archive,
        "UnexpectedValueException",
        "Cannot write out phar archive, phar is read-only",
    )?;
    let is_present = shared_archive
        .borrow()
        .manifest
        .find_entry(&entry_name)
        .is_some_and(|phar_entry| !phar_entry.is_deleted);
    if !is_present {
        return Err(throw_error(
            "BadMethodCallException",
            format!(
                "Entry {} does not exist and cannot be deleted",
                describe_bytes(&entry_name)
            ),
        ));
    }
    {
        let mut archive_data = shared_archive.borrow_mut();
        if let Some(phar_entry) = archive_data.manifest.find_entry_mut(&entry_name) {
            phar_entry.is_deleted = true;
            phar_entry.is_modified = true;
        }
        archive_data.is_modified = true;
    }
    flush_unless_buffering(native_context, &shared_archive)?;
    Ok(PhpValue::Bool(true))
}

fn run_offset_set(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let entry_name = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    let content_value = native_context.read_argument(1).resolve_reference();
    check_archive_writable(
        native_context,
        &shared_archive,
        "BadMethodCallException",
        "Write operations disabled by the php.ini setting phar.readonly",
    )?;
    let archive_path = shared_archive.borrow().describe_file_path();
    if entry_name == b".phar/stub.php" {
        return Err(throw_error(
            "BadMethodCallException",
            format!(
                "Cannot set stub \".phar/stub.php\" directly in phar \"{archive_path}\", use setStub"
            ),
        ));
    }
    if entry_name == b".phar/alias.txt" {
        return Err(throw_error(
            "BadMethodCallException",
            format!(
                "Cannot set alias \".phar/alias.txt\" directly in phar \"{archive_path}\", use setAlias"
            ),
        ));
    }
    if is_magic_phar_path(&entry_name) {
        return Err(throw_error(
            "BadMethodCallException",
            "Cannot set any files or directories in magic \".phar\" directory",
        ));
    }
    let content_bytes = match &content_value {
        PhpValue::Resource(resource_handle) => {
            match nphp_ext_api::php_stream::PhpStream::find_resource_stream(resource_handle)
                .map(|php_stream| php_stream.read_remaining(native_context, None))
            {
                Some(content_bytes) => content_bytes,
                None => {
                    return Err(throw_error(
                        "BadMethodCallException",
                        format!(
                            "Entry {} could not be written to",
                            describe_bytes(&entry_name)
                        ),
                    ));
                }
            }
        }
        other_value => native_context
            .convert_to_string(other_value)?
            .get_byte_slice()
            .to_vec(),
    };
    add_archive_file(native_context, &shared_archive, &entry_name, content_bytes)?;
    Ok(PhpValue::Null)
}

fn run_offset_unset(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let entry_name = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    check_archive_writable(
        native_context,
        &shared_archive,
        "BadMethodCallException",
        "Write operations disabled by the php.ini setting phar.readonly",
    )?;
    let is_present = shared_archive
        .borrow()
        .manifest
        .find_entry(&entry_name)
        .is_some_and(|phar_entry| !phar_entry.is_deleted);
    if is_present {
        remove_archive_entry(native_context, &shared_archive, &entry_name);
    }
    Ok(PhpValue::Null)
}

/// `Phar::extractTo()` (php-src's `phar_extract_file()` for each entry).
fn run_extract_to(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let target_directory = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    let file_value = native_context.read_argument(1).resolve_reference();
    let can_overwrite = native_context.read_bool_argument(2);
    let wanted_items: Option<Vec<Vec<u8>>> = match &file_value {
        PhpValue::Null => None,
        PhpValue::String(file_name) => Some(vec![file_name.get_byte_slice().to_vec()]),
        PhpValue::Array(file_array) => {
            let mut wanted_items = Vec::new();
            for (_, item_value) in file_array.iterate_entry_items() {
                match item_value.resolve_reference() {
                    PhpValue::String(file_name) => {
                        wanted_items.push(file_name.get_byte_slice().to_vec())
                    }
                    _ => {
                        return Err(throw_error(
                            "InvalidArgumentException",
                            "Invalid argument, array of filenames to extract contains non-string value",
                        ));
                    }
                }
            }
            Some(wanted_items)
        }
        _ => None,
    };
    let archive_path = shared_archive.borrow().describe_file_path();
    let entry_name_items: Vec<Vec<u8>> = {
        let archive_data = shared_archive.borrow();
        match &wanted_items {
            None => archive_data
                .manifest
                .iterate_entry_items()
                .filter(|phar_entry| !phar_entry.is_deleted)
                .map(|phar_entry| phar_entry.entry_name.clone())
                .collect(),
            Some(wanted_items) => {
                let mut entry_name_items = Vec::new();
                for wanted_name in wanted_items {
                    if archive_data.manifest.find_entry(wanted_name).is_some() {
                        entry_name_items.push(wanted_name.clone());
                        continue;
                    }
                    let mut directory_prefix = wanted_name.clone();
                    if directory_prefix.last() != Some(&b'/') {
                        directory_prefix.push(b'/');
                    }
                    let child_items: Vec<Vec<u8>> = archive_data
                        .manifest
                        .iterate_entry_items()
                        .filter(|phar_entry| phar_entry.entry_name.starts_with(&directory_prefix))
                        .map(|phar_entry| phar_entry.entry_name.clone())
                        .collect();
                    if child_items.is_empty() {
                        return Err(throw_error(
                            "PharException",
                            format!(
                                "phar error: attempted to extract non-existent file or directory \"{}\" from phar \"{archive_path}\"",
                                describe_bytes(wanted_name)
                            ),
                        ));
                    }
                    entry_name_items.extend(child_items);
                }
                entry_name_items
            }
        }
    };
    let file_access = native_context.get_file_access();
    let target_path = PathBuf::from(OsStr::from_bytes(&target_directory));
    if file_access.read_file_metadata(&target_path, true).is_ok()
        && !file_access.is_directory_path(&target_path)
    {
        return Err(throw_error(
            "RuntimeException",
            format!(
                "Unable to use path \"{}\" for extraction, it is a file, must be a directory",
                describe_bytes(&target_directory)
            ),
        ));
    }
    for entry_name in entry_name_items {
        if is_magic_phar_path(&entry_name) {
            continue;
        }
        let (is_directory, entry_flags) = {
            let archive_data = shared_archive.borrow();
            let Some(phar_entry) = archive_data.manifest.find_entry(&entry_name) else {
                continue;
            };
            (phar_entry.is_directory, phar_entry.entry_flags)
        };
        let fixed_name = crate::phar_path::fix_entry_path(&entry_name);
        let mut full_path = target_directory.clone();
        full_path.extend_from_slice(&fixed_name);
        let full_os_path = PathBuf::from(OsStr::from_bytes(&full_path));
        let extract_error = |reason_text: String| {
            throw_error(
                "PharException",
                format!("Extraction from phar \"{archive_path}\" failed: {reason_text}"),
            )
        };
        if !can_overwrite && file_access.read_file_metadata(&full_os_path, false).is_ok() {
            return Err(extract_error(format!(
                "Cannot extract \"{}\" to \"{}\", path already exists",
                describe_bytes(&entry_name),
                describe_bytes(&full_path)
            )));
        }
        let parent_path = if is_directory {
            full_os_path.clone()
        } else {
            full_os_path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default()
        };
        if !file_access.is_directory_path(&parent_path)
            && file_access
                .create_directory(&parent_path, 0o777, true)
                .is_err()
        {
            return Err(extract_error(format!(
                "Cannot extract \"{}\", could not create directory \"{}\"",
                describe_bytes(&entry_name),
                parent_path.display()
            )));
        }
        if is_directory {
            continue;
        }
        let content_bytes = read_entry_content(&shared_archive, &entry_name).map_err(|error_message| {
            extract_error(format!(
                "Cannot extract \"{}\" to \"{}\", unable to open internal file pointer: {error_message}",
                describe_bytes(&entry_name),
                describe_bytes(&full_path)
            ))
        })?;
        if file_access
            .write_file_bytes(&full_os_path, &content_bytes, FileWriteMode::ReplaceContent)
            .is_err()
        {
            return Err(extract_error(format!(
                "Cannot extract \"{}\", could not open for writing \"{}\"",
                describe_bytes(&entry_name),
                describe_bytes(&full_path)
            )));
        }
        let _ = file_access.set_permission_mode(&full_os_path, entry_flags & ENTRY_PERMISSION_MASK);
    }
    Ok(PhpValue::Bool(true))
}

/// The compression of every file (`compressFiles()`, `decompressFiles()`).
fn set_files_compression(
    native_context: &mut dyn NativeContext,
    compression_flag: u32,
) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    if is_readonly_setting(native_context) && !shared_archive.borrow().is_data {
        return Err(throw_error(
            "UnexpectedValueException",
            "Phar is readonly, cannot change compression",
        ));
    }
    {
        let archive_data = shared_archive.borrow();
        if archive_data.is_tar && compression_flag != 0 {
            return Err(throw_error(
                "BadMethodCallException",
                "Cannot compress with Gzip compression, tar archives cannot compress individual files, use compress() to compress the whole archive",
            ));
        }
    }
    let entry_name_items: Vec<Vec<u8>> = shared_archive
        .borrow()
        .manifest
        .iterate_entry_items()
        .filter(|phar_entry| !phar_entry.is_directory && !phar_entry.is_deleted)
        .map(|phar_entry| phar_entry.entry_name.clone())
        .collect();
    for entry_name in entry_name_items {
        let content_bytes = read_entry_content(&shared_archive, &entry_name)
            .map_err(|error_message| throw_error("PharException", error_message))?;
        let mut archive_data = shared_archive.borrow_mut();
        if let Some(phar_entry) = archive_data.manifest.find_entry_mut(&entry_name) {
            phar_entry.entry_flags =
                (phar_entry.entry_flags & !ENTRY_COMPRESSION_MASK) | compression_flag;
            phar_entry.changed_content = Some(content_bytes);
            phar_entry.is_modified = true;
        }
        archive_data.is_modified = true;
    }
    flush_unless_buffering(native_context, &shared_archive)?;
    Ok(PhpValue::Null)
}

fn run_compress_files(native_context: &mut dyn NativeContext) -> NativeResult {
    let compression_method = native_context.read_int_argument(0);
    match u32::try_from(compression_method) {
        Ok(ENTRY_COMPRESSED_GZ) => set_files_compression(native_context, ENTRY_COMPRESSED_GZ),
        Ok(ENTRY_COMPRESSED_BZ2) => Err(throw_error(
            "BadMethodCallException",
            "Cannot compress files within archive with bz2, enable ext/bz2 in php.ini",
        )),
        _ => Err(throw_error(
            "InvalidArgumentException",
            "Unknown compression specified, please pass one of Phar::GZ or Phar::BZ2",
        )),
    }
}

fn run_decompress_files(native_context: &mut dyn NativeContext) -> NativeResult {
    set_files_compression(native_context, 0)?;
    Ok(PhpValue::Bool(true))
}

fn run_copy(native_context: &mut dyn NativeContext) -> NativeResult {
    let shared_archive = read_this_archive(native_context)?;
    let from_name = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    let to_name = native_context
        .read_string_argument(1)
        .get_byte_slice()
        .to_vec();
    if is_readonly_setting(native_context) && !shared_archive.borrow().is_data {
        return Err(throw_error(
            "UnexpectedValueException",
            format!(
                "Cannot copy \"{}\" to \"{}\", phar is read-only",
                describe_bytes(&from_name),
                describe_bytes(&to_name)
            ),
        ));
    }
    let archive_path = shared_archive.borrow().describe_file_path();
    let is_present = shared_archive
        .borrow()
        .manifest
        .find_entry(&from_name)
        .is_some_and(|phar_entry| !phar_entry.is_deleted);
    if !is_present {
        return Err(throw_error(
            "UnexpectedValueException",
            format!(
                "file \"{}\" does not exist in phar {archive_path}",
                describe_bytes(&from_name)
            ),
        ));
    }
    if shared_archive
        .borrow()
        .manifest
        .find_entry(&to_name)
        .is_some_and(|phar_entry| !phar_entry.is_deleted)
    {
        return Err(throw_error(
            "UnexpectedValueException",
            format!(
                "file \"{}\" cannot be copied to file \"{}\", file must not already exist in phar {archive_path}",
                describe_bytes(&from_name),
                describe_bytes(&to_name)
            ),
        ));
    }
    let content_bytes = read_entry_content(&shared_archive, &from_name)
        .map_err(|error_message| throw_error("UnexpectedValueException", error_message))?;
    add_archive_file(
        native_context,
        &shared_archive,
        &to_name,
        content_bytes.to_vec(),
    )?;
    Ok(PhpValue::Bool(true))
}

/// `PharFileInfo::__construct()`.
fn run_info_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = read_this_handle(native_context)?;
    let file_name = native_context
        .read_string_argument(0)
        .get_byte_slice()
        .to_vec();
    if read_object_table(native_context)
        .entry_map
        .contains_key(&this_object.get_object_id())
    {
        return Err(throw_error(
            "BadMethodCallException",
            "Cannot call constructor twice",
        ));
    }
    let split_result = if file_name.len() < 7 || &file_name[..7] != b"phar://" {
        Err(None)
    } else {
        split_archive_name(native_context, &file_name, 2, 0)
    };
    let Ok(split_url) = split_result else {
        return Err(throw_error(
            "RuntimeException",
            format!(
                "'{}' is not a valid phar archive URL (must have at least phar://filename.phar)",
                describe_bytes(&file_name)
            ),
        ));
    };
    let shared_archive =
        match open_archive_file(native_context, &split_url.archive_name, None, true) {
            Ok(shared_archive) => shared_archive,
            Err(error_message) => {
                return Err(throw_error(
                    "RuntimeException",
                    match error_message {
                        Some(error_message) => format!(
                            "Cannot open phar file '{}': {error_message}",
                            describe_bytes(&file_name)
                        ),
                        None => format!("Cannot open phar file '{}'", describe_bytes(&file_name)),
                    },
                ));
            }
        };
    let entry_name = split_url.entry_path[1..].to_vec();
    let lookup_result = {
        let archive_data = shared_archive.borrow();
        if is_magic_phar_path(&entry_name) {
            Err(
                "phar error: cannot directly access magic \".phar\" directory or files within it"
                    .to_string(),
            )
        } else {
            find_entry_or_directory(&archive_data, &entry_name)
        }
    };
    let is_directory = match lookup_result {
        Ok(is_directory) => is_directory,
        Err(error_message) => {
            return Err(throw_error(
                "RuntimeException",
                format!(
                    "Cannot access phar file entry '{}' in archive '{}'{}{}",
                    describe_bytes(&split_url.entry_path),
                    describe_bytes(&split_url.archive_name),
                    if error_message.is_empty() { "" } else { ", " },
                    error_message
                ),
            ));
        }
    };
    let is_temp_directory = is_directory
        && shared_archive
            .borrow()
            .manifest
            .find_entry(&entry_name)
            .is_none();
    read_object_table(native_context).entry_map.insert(
        this_object.get_object_id(),
        (shared_archive, entry_name, is_temp_directory),
    );
    let parent_target = FunctionTarget::ClassMethod {
        class_name: PhpString::from("SplFileInfo"),
        method_name: PhpString::from("__construct"),
    };
    native_context.get_engine_inspector().call_function_target(
        &parent_target,
        Some(this_object),
        &PhpArray::create_list(vec![make_bytes_value(&file_name)]),
    )?;
    Ok(PhpValue::Null)
}

/// The entry of `$this`, cloned, when it is a real one.
fn read_info_entry(
    native_context: &mut dyn NativeContext,
) -> Result<
    (
        SharedArchive,
        Option<crate::phar_archive::PharEntry>,
        Vec<u8>,
    ),
    NativeError,
> {
    let (shared_archive, entry_name, _) = read_this_entry(native_context)?;
    let phar_entry = shared_archive
        .borrow()
        .manifest
        .find_entry(&entry_name)
        .cloned();
    Ok((shared_archive, phar_entry, entry_name))
}

fn run_info_get_compressed_size(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, phar_entry, _) = read_info_entry(native_context)?;
    Ok(PhpValue::Int(phar_entry.map_or(0, |phar_entry| {
        i64::from(phar_entry.compressed_size)
    })))
}

fn run_info_get_crc32(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, phar_entry, _) = read_info_entry(native_context)?;
    let phar_entry = phar_entry.unwrap_or_else(|| crate::phar_archive::PharEntry {
        is_directory: true,
        ..crate::phar_archive::PharEntry::default()
    });
    if phar_entry.is_directory {
        return Err(throw_error(
            "BadMethodCallException",
            "Phar entry is a directory, does not have a CRC",
        ));
    }
    if phar_entry.is_crc_checked {
        return Ok(PhpValue::Int(i64::from(phar_entry.crc_checksum)));
    }
    Err(throw_error(
        "BadMethodCallException",
        "Phar entry was not CRC checked",
    ))
}

fn run_info_get_content(native_context: &mut dyn NativeContext) -> NativeResult {
    let (shared_archive, phar_entry, entry_name) = read_info_entry(native_context)?;
    let archive_path = shared_archive.borrow().describe_file_path();
    if phar_entry
        .as_ref()
        .is_none_or(|phar_entry| phar_entry.is_directory)
    {
        return Err(throw_error(
            "BadMethodCallException",
            format!(
                "phar error: Cannot retrieve contents, \"{}\" in phar \"{archive_path}\" is a directory",
                describe_bytes(&entry_name)
            ),
        ));
    }
    match read_entry_content(&shared_archive, &entry_name) {
        Ok(content_bytes) => Ok(make_bytes_value(&content_bytes)),
        Err(error_message) => Err(throw_error(
            "BadMethodCallException",
            format!(
                "phar error: Cannot retrieve contents, \"{}\" in phar \"{archive_path}\": {error_message}",
                describe_bytes(&entry_name)
            ),
        )),
    }
}

fn run_info_get_metadata(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, phar_entry, _) = read_info_entry(native_context)?;
    let option_value = native_context.read_argument(0);
    let (metadata_bytes, metadata_value) = phar_entry
        .map(|phar_entry| (phar_entry.metadata_bytes, phar_entry.metadata_value))
        .unwrap_or_default();
    read_metadata_value(native_context, metadata_bytes, metadata_value, option_value)
}

fn run_info_has_metadata(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, phar_entry, _) = read_info_entry(native_context)?;
    Ok(PhpValue::Bool(phar_entry.is_some_and(|phar_entry| {
        phar_entry.metadata_bytes.is_some() || phar_entry.metadata_value.is_some()
    })))
}

/// The checks before an entry's metadata changes.
fn check_info_writable(
    native_context: &mut dyn NativeContext,
    action_text: &str,
) -> Result<(SharedArchive, Vec<u8>), NativeError> {
    let (shared_archive, entry_name, is_temp_directory) = read_this_entry(native_context)?;
    if is_readonly_setting(native_context) && !shared_archive.borrow().is_data {
        return Err(throw_error(
            "BadMethodCallException",
            "Write operations disabled by the php.ini setting phar.readonly",
        ));
    }
    if is_temp_directory {
        return Err(throw_error(
            "BadMethodCallException",
            format!(
                "Phar entry is a temporary directory (not an actual entry in the archive), cannot {action_text}"
            ),
        ));
    }
    Ok((shared_archive, entry_name))
}

fn run_info_set_metadata(native_context: &mut dyn NativeContext) -> NativeResult {
    let metadata_value = native_context.read_argument(0);
    let (shared_archive, entry_name) = check_info_writable(native_context, "set metadata")?;
    {
        let mut archive_data = shared_archive.borrow_mut();
        if let Some(phar_entry) = archive_data.manifest.find_entry_mut(&entry_name) {
            phar_entry.metadata_bytes = None;
            phar_entry.metadata_value = Some(metadata_value);
            phar_entry.is_modified = true;
        }
        archive_data.is_modified = true;
    }
    flush_unless_buffering(native_context, &shared_archive)?;
    Ok(PhpValue::Null)
}

fn run_info_del_metadata(native_context: &mut dyn NativeContext) -> NativeResult {
    let (shared_archive, entry_name) = check_info_writable(native_context, "delete metadata")?;
    let had_metadata = {
        let mut archive_data = shared_archive.borrow_mut();
        let had_metadata = archive_data
            .manifest
            .find_entry_mut(&entry_name)
            .map(|phar_entry| {
                let had_metadata =
                    phar_entry.metadata_bytes.is_some() || phar_entry.metadata_value.is_some();
                phar_entry.metadata_bytes = None;
                phar_entry.metadata_value = None;
                phar_entry.is_modified |= had_metadata;
                had_metadata
            })
            .unwrap_or(false);
        archive_data.is_modified |= had_metadata;
        had_metadata
    };
    if had_metadata {
        flush_unless_buffering(native_context, &shared_archive)?;
    }
    Ok(PhpValue::Bool(true))
}

fn run_info_get_phar_flags(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, phar_entry, _) = read_info_entry(native_context)?;
    Ok(PhpValue::Int(phar_entry.map_or(0, |phar_entry| {
        i64::from(phar_entry.entry_flags & !(ENTRY_PERMISSION_MASK | ENTRY_COMPRESSION_MASK))
    })))
}

fn run_info_is_compressed(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, phar_entry, _) = read_info_entry(native_context)?;
    let compression_method = native_context.read_optional_int_argument(0).unwrap_or(9999);
    let entry_flags = phar_entry.map_or(0, |phar_entry| phar_entry.entry_flags);
    match compression_method {
        9999 => Ok(PhpValue::Bool(entry_flags & ENTRY_COMPRESSION_MASK != 0)),
        compression_method if compression_method == i64::from(ENTRY_COMPRESSED_GZ) => {
            Ok(PhpValue::Bool(entry_flags & ENTRY_COMPRESSED_GZ != 0))
        }
        compression_method if compression_method == i64::from(ENTRY_COMPRESSED_BZ2) => {
            Ok(PhpValue::Bool(entry_flags & ENTRY_COMPRESSED_BZ2 != 0))
        }
        _ => Err(throw_error(
            "BadMethodCallException",
            "Unknown compression type specified",
        )),
    }
}

fn run_info_is_crc_checked(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, phar_entry, _) = read_info_entry(native_context)?;
    Ok(PhpValue::Bool(
        phar_entry.is_some_and(|phar_entry| phar_entry.is_crc_checked),
    ))
}

fn run_info_chmod(native_context: &mut dyn NativeContext) -> NativeResult {
    let permission_mode = native_context.read_int_argument(0);
    let (shared_archive, entry_name, is_temp_directory) = read_this_entry(native_context)?;
    let archive_path = shared_archive.borrow().describe_file_path();
    if is_temp_directory {
        return Err(throw_error(
            "BadMethodCallException",
            format!(
                "Phar entry \"{}\" is a temporary directory (not an actual entry in the archive), cannot chmod",
                describe_bytes(&entry_name)
            ),
        ));
    }
    if is_readonly_setting(native_context) && !shared_archive.borrow().is_data {
        return Err(throw_error(
            "PharException",
            format!(
                "Cannot modify permissions for file \"{}\" in phar \"{archive_path}\", write operations are prohibited",
                describe_bytes(&entry_name)
            ),
        ));
    }
    {
        let mut archive_data = shared_archive.borrow_mut();
        if let Some(phar_entry) = archive_data.manifest.find_entry_mut(&entry_name) {
            phar_entry.entry_flags = (phar_entry.entry_flags & !ENTRY_PERMISSION_MASK)
                | (permission_mode as u32 & ENTRY_PERMISSION_MASK);
            phar_entry.is_modified = true;
        }
        archive_data.is_modified = true;
    }
    nphp_ext_api::php_stream::clear_stat_cache(native_context);
    flush_unless_buffering(native_context, &shared_archive)?;
    Ok(PhpValue::Null)
}

/// `PharFileInfo::compress()` and `decompress()`.
fn set_entry_compression(
    native_context: &mut dyn NativeContext,
    compression_flag: u32,
    readonly_text: &str,
) -> NativeResult {
    let (shared_archive, entry_name, _) = read_this_entry(native_context)?;
    let (is_directory, is_tar) = {
        let archive_data = shared_archive.borrow();
        let is_directory = archive_data
            .manifest
            .find_entry(&entry_name)
            .is_none_or(|phar_entry| phar_entry.is_directory);
        (is_directory, archive_data.is_tar)
    };
    if is_tar && compression_flag != 0 {
        return Err(throw_error(
            "BadMethodCallException",
            "Cannot compress with Gzip compression, not possible with tar-based phar archives",
        ));
    }
    if is_directory {
        return Err(throw_error(
            "BadMethodCallException",
            "Phar entry is a directory, cannot set compression",
        ));
    }
    if is_readonly_setting(native_context) && !shared_archive.borrow().is_data {
        return Err(throw_error("BadMethodCallException", readonly_text));
    }
    let content_bytes = read_entry_content(&shared_archive, &entry_name)
        .map_err(|error_message| throw_error("BadMethodCallException", error_message))?;
    {
        let mut archive_data = shared_archive.borrow_mut();
        if let Some(phar_entry) = archive_data.manifest.find_entry_mut(&entry_name) {
            phar_entry.entry_flags =
                (phar_entry.entry_flags & !ENTRY_COMPRESSION_MASK) | compression_flag;
            phar_entry.changed_content = Some(content_bytes);
            phar_entry.is_modified = true;
        }
        archive_data.is_modified = true;
    }
    flush_unless_buffering(native_context, &shared_archive)?;
    Ok(PhpValue::Bool(true))
}

fn run_info_compress(native_context: &mut dyn NativeContext) -> NativeResult {
    let compression_method = native_context.read_int_argument(0);
    match u32::try_from(compression_method) {
        Ok(ENTRY_COMPRESSED_GZ) => set_entry_compression(
            native_context,
            ENTRY_COMPRESSED_GZ,
            "Phar is readonly, cannot change compression",
        ),
        Ok(ENTRY_COMPRESSED_BZ2) => Err(throw_error(
            "BadMethodCallException",
            "Cannot compress with bzip2 compression, bz2 extension is not enabled",
        )),
        _ => Err(throw_error(
            "BadMethodCallException",
            "Unknown compression type specified",
        )),
    }
}

fn run_info_decompress(native_context: &mut dyn NativeContext) -> NativeResult {
    set_entry_compression(native_context, 0, "Phar is readonly, cannot decompress")
}
