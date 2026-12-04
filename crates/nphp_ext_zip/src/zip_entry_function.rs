//! The deprecated procedural API of php-src's `php_zip.c`: `zip_open()`,
//! `zip_read()` and the `zip_entry_*()` functions, on "Zip Directory" and
//! "Zip Entry" resources.

use std::cell::Cell;
use std::ffi::c_int;
use std::rc::Rc;

use nphp_ext_api::nphp_runtime::php_resource::WeakResourceHandle;
use nphp_ext_api::php_stream;
use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpValue, ResourceHandle,
    make_string_value,
};
use nphp_libzip_sys as libzip;

use crate::zip_archive::{EntryStat, read_entry_bytes, stat_entry_index};
use crate::{check_path_argument, create_empty_argument_error, make_c_text};
use nphp_ext_api::virtual_path::expand_file_path;

const DIRECTORY_RESOURCE_TYPE: &str = "Zip Directory";
const ENTRY_RESOURCE_TYPE: &str = "Zip Entry";

/// An archive opened by `zip_open()`; closed when the last of the
/// directory resource and its entries goes away.
struct DirectoryArchive {
    archive_pointer: *mut libzip::zip_t,
}

impl Drop for DirectoryArchive {
    fn drop(&mut self) {
        // SAFETY: the archive is open and nothing else uses it any more.
        unsafe {
            if libzip::zip_close(self.archive_pointer) != 0 {
                libzip::zip_discard(self.archive_pointer);
            }
        }
    }
}

/// php-src's `zip_rsrc`.
struct DirectoryResource {
    directory_archive: Rc<DirectoryArchive>,
    current_index: Cell<u64>,
    entry_count: i64,
}

/// php-src's `zip_read_rsrc`: an entry open for reading.
struct EntryResource {
    entry_file: Cell<*mut libzip::zip_file_t>,
    entry_stat: EntryStat,
    /// The directory it came from, to check it still exists.
    directory_resource: WeakResourceHandle,
    /// Keeps the archive open while the entry is (only held, never read).
    #[allow(dead_code)]
    directory_archive: Rc<DirectoryArchive>,
}

impl EntryResource {
    fn close_entry(&self) {
        let entry_file = self.entry_file.replace(std::ptr::null_mut());
        if !entry_file.is_null() {
            // SAFETY: the entry was open; it is closed once.
            unsafe { libzip::zip_fclose(entry_file) };
        }
    }
}

impl Drop for EntryResource {
    fn drop(&mut self) {
        self.close_entry();
    }
}

/// php-src's `zend_fetch_resource()` of an argument: a `TypeError` for
/// anything else.
fn fetch_resource_argument<PayloadType: 'static>(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    parameter_name: &str,
    resource_type: &str,
) -> Result<(ResourceHandle, Rc<PayloadType>), NativeError> {
    let argument_value = native_context
        .read_argument(parameter_index)
        .resolve_reference();
    let PhpValue::Resource(resource_handle) = argument_value else {
        return Err(php_stream::create_resource_type_error(
            native_context,
            parameter_index,
            parameter_name,
            &argument_value,
        ));
    };
    match resource_handle.get_payload::<PayloadType>() {
        Some(resource_payload) => Ok((resource_handle, resource_payload)),
        None => Err(NativeError::create_type_error(format!(
            "{}(): supplied resource is not a valid {resource_type} resource",
            native_context.get_function_name()
        ))),
    }
}

/// `zip_open(string $filename): resource|int|false`
pub(crate) fn run_zip_open(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_name = check_path_argument(native_context, 0, "filename")?;
    if file_name.is_empty() {
        return Err(create_empty_argument_error(native_context, 1, "filename"));
    }
    let file_access = native_context.get_file_access();
    let Some(resolved_path) = expand_file_path(file_access.as_ref(), file_name.get_byte_slice())
    else {
        native_context.report_warning("No such file or directory");
        return Ok(PhpValue::Bool(false));
    };
    let path_text = make_c_text(&resolved_path);
    let mut error_code: c_int = 0;
    // SAFETY: libzip opens the archive by path.
    let archive_pointer = unsafe { libzip::zip_open(path_text.as_ptr(), 0, &mut error_code) };
    if archive_pointer.is_null() {
        return Ok(PhpValue::Int(i64::from(error_code)));
    }
    // SAFETY: the archive is open.
    let entry_count = unsafe { libzip::zip_get_num_entries(archive_pointer, 0) };
    Ok(PhpValue::Resource(ResourceHandle::create_resource(
        DIRECTORY_RESOURCE_TYPE,
        Rc::new(DirectoryResource {
            directory_archive: Rc::new(DirectoryArchive { archive_pointer }),
            current_index: Cell::new(0),
            entry_count,
        }),
    )))
}

/// `zip_close($zip): void`
pub(crate) fn run_zip_close(native_context: &mut dyn NativeContext) -> NativeResult {
    let (resource_handle, _) = fetch_resource_argument::<DirectoryResource>(
        native_context,
        0,
        "zip",
        DIRECTORY_RESOURCE_TYPE,
    )?;
    resource_handle.close_resource();
    Ok(PhpValue::Null)
}

/// `zip_read($zip): resource|false`
pub(crate) fn run_zip_read(native_context: &mut dyn NativeContext) -> NativeResult {
    let (resource_handle, directory_resource) = fetch_resource_argument::<DirectoryResource>(
        native_context,
        0,
        "zip",
        DIRECTORY_RESOURCE_TYPE,
    )?;
    let current_index = directory_resource.current_index.get();
    if directory_resource.entry_count < 0 || current_index >= directory_resource.entry_count as u64
    {
        return Ok(PhpValue::Bool(false));
    }
    let archive_pointer = directory_resource.directory_archive.archive_pointer;
    let Some(entry_stat) = stat_entry_index(archive_pointer, current_index as i64, 0) else {
        return Ok(PhpValue::Bool(false));
    };
    // SAFETY: the archive is open; the entry resource closes the entry.
    let entry_file = unsafe { libzip::zip_fopen_index(archive_pointer, current_index, 0) };
    if entry_file.is_null() {
        return Ok(PhpValue::Bool(false));
    }
    directory_resource.current_index.set(current_index + 1);
    Ok(PhpValue::Resource(ResourceHandle::create_resource(
        ENTRY_RESOURCE_TYPE,
        Rc::new(EntryResource {
            entry_file: Cell::new(entry_file),
            entry_stat,
            directory_resource: resource_handle.downgrade_handle(),
            directory_archive: directory_resource.directory_archive.clone(),
        }),
    )))
}

/// `zip_entry_open($zip_dp, $zip_entry, string $mode = "rb"): bool`
pub(crate) fn run_zip_entry_open(native_context: &mut dyn NativeContext) -> NativeResult {
    // php-src's `zend_parse_parameters("rr|s")` checks both types first.
    for (parameter_index, parameter_name) in [(0, "zip_dp"), (1, "zip_entry")] {
        let argument_value = native_context
            .read_argument(parameter_index)
            .resolve_reference();
        if !matches!(argument_value, PhpValue::Resource(_)) {
            return Err(php_stream::create_resource_type_error(
                native_context,
                parameter_index,
                parameter_name,
                &argument_value,
            ));
        }
    }
    let (_, entry_resource) = fetch_resource_argument::<EntryResource>(
        native_context,
        1,
        "zip_entry",
        ENTRY_RESOURCE_TYPE,
    )?;
    fetch_resource_argument::<DirectoryResource>(
        native_context,
        0,
        "zip_dp",
        DIRECTORY_RESOURCE_TYPE,
    )?;
    Ok(PhpValue::Bool(!entry_resource.entry_file.get().is_null()))
}

/// `zip_entry_close($zip_entry): bool`
pub(crate) fn run_zip_entry_close(native_context: &mut dyn NativeContext) -> NativeResult {
    let (resource_handle, entry_resource) = fetch_resource_argument::<EntryResource>(
        native_context,
        0,
        "zip_entry",
        ENTRY_RESOURCE_TYPE,
    )?;
    entry_resource.close_entry();
    resource_handle.close_resource();
    Ok(PhpValue::Bool(true))
}

/// `zip_entry_read($zip_entry, int $len = 1024): string|false`
pub(crate) fn run_zip_entry_read(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, entry_resource) = fetch_resource_argument::<EntryResource>(
        native_context,
        0,
        "zip_entry",
        ENTRY_RESOURCE_TYPE,
    )?;
    let mut wanted_length = native_context.read_int_argument(1);
    if wanted_length <= 0 {
        wanted_length = 1024;
    }
    let entry_file = entry_resource.entry_file.get();
    if entry_file.is_null() {
        return Ok(PhpValue::Bool(false));
    }
    Ok(make_string_value(
        &read_entry_bytes(entry_file, wanted_length as u64).unwrap_or_default(),
    ))
}

/// The resource of a `zip_entry_*()` information function, `None` when
/// php-src returns false (the entry or its directory is gone).
fn read_entry_information(
    native_context: &mut dyn NativeContext,
) -> Result<Option<Rc<EntryResource>>, NativeError> {
    let (_, entry_resource) = fetch_resource_argument::<EntryResource>(
        native_context,
        0,
        "zip_entry",
        ENTRY_RESOURCE_TYPE,
    )?;
    if entry_resource.entry_file.get().is_null()
        || entry_resource.directory_resource.upgrade_handle().is_none()
    {
        return Ok(None);
    }
    Ok(Some(entry_resource))
}

/// `zip_entry_name($zip_entry): string|false`
pub(crate) fn run_zip_entry_name(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(match read_entry_information(native_context)? {
        Some(entry_resource) => make_string_value(&entry_resource.entry_stat.entry_name),
        None => PhpValue::Bool(false),
    })
}

/// `zip_entry_compressedsize($zip_entry): int|false`
pub(crate) fn run_zip_entry_compressedsize(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(match read_entry_information(native_context)? {
        Some(entry_resource) => PhpValue::Int(entry_resource.entry_stat.compressed_size as i64),
        None => PhpValue::Bool(false),
    })
}

/// `zip_entry_filesize($zip_entry): int|false`
pub(crate) fn run_zip_entry_filesize(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(match read_entry_information(native_context)? {
        Some(entry_resource) => PhpValue::Int(entry_resource.entry_stat.entry_size as i64),
        None => PhpValue::Bool(false),
    })
}

/// `zip_entry_compressionmethod($zip_entry): string|false`
pub(crate) fn run_zip_entry_compressionmethod(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let Some(entry_resource) = read_entry_information(native_context)? else {
        return Ok(PhpValue::Bool(false));
    };
    let method_name: &[u8] = match entry_resource.entry_stat.compression_method {
        0 => b"stored",
        1 => b"shrunk",
        2..=5 => b"reduced",
        6 => b"imploded",
        7 => b"tokenized",
        8 => b"deflated",
        9 => b"deflatedX",
        10 => b"implodedX",
        _ => return Ok(PhpValue::Bool(false)),
    };
    Ok(make_string_value(method_name))
}
