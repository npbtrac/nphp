//! PHP's `libxml` extension, ported from php-src's `ext/libxml/libxml.c`
//! (PHP 8.5.13) on the vendored libxml2 (`nphp_libxml2_sys`).
//!
//! It owns what every XML extension shares: libxml2's error messages
//! (warnings, or `LibXMLError`s with `libxml_use_internal_errors()`), the
//! user's external entity loader, and file access, which goes through
//! nphp's streams as PHP's does (`libxml_set_streams_context()`).
//!
//! libxml2 reports errors and reads files through C callbacks. While an
//! extension runs libxml2 code ([`run_libxml_operation`]), the running
//! handler's `NativeContext` is kept for those callbacks
//! ([`with_active_context`]).

use std::cell::{Cell, RefCell};
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::rc::Rc;
use std::sync::OnceLock;

use nphp_ext_api::php_stream::{self, PhpStream, StreamOpenFlag};
use nphp_ext_api::{
    ArrayKey, ExtensionModule, NativeContext, NativeContextShortcut, NativeError, NativeHandler,
    NativeResult, PhpArray, PhpString, PhpValue, ResourceHandle, make_string_value,
};
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlChar, xmlNode};

mod node_freeing;
mod node_sharing;

pub use node_freeing::{free_node_list, free_node_resource, set_old_namespace};
pub use node_sharing::{
    DocumentHolder, DocumentProps, NodeAttacher, NodeExporter, NodeWrapper, append_output_bytes,
    attach_object_node, dump_document_text, dump_node_text, import_object_node, is_node_held,
    is_node_pinned, pin_node, register_node_attacher, register_node_export, register_node_wrapper,
    release_node_pin, wrap_libxml_node,
};

/// The `libxml` extension.
pub static LIBXML_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "libxml",
    extension_version: "8.5.13",
    stub_source: include_str!("libxml.stub.php"),
    function_items: LIBXML_FUNCTION_ITEMS,
    method_items: &[],
    class_items: &[],
    constant_items: Some(add_libxml_constants),
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

const LIBXML_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("libxml_set_streams_context", run_set_streams_context),
    ("libxml_use_internal_errors", run_use_internal_errors),
    ("libxml_get_last_error", run_get_last_error),
    ("libxml_get_errors", run_get_errors),
    ("libxml_clear_errors", run_clear_errors),
    ("libxml_disable_entity_loader", run_disable_entity_loader),
    (
        "libxml_set_external_entity_loader",
        run_set_external_entity_loader,
    ),
    (
        "libxml_get_external_entity_loader",
        run_get_external_entity_loader,
    ),
];

/// The constants whose value is the library's.
fn add_libxml_constants(constant_items: &mut Vec<(String, PhpValue)>) {
    constant_items.push((
        "LIBXML_VERSION".to_string(),
        PhpValue::Int(libxml2_sys::LIBXML_VERSION_NUMBER),
    ));
    constant_items.push((
        "LIBXML_DOTTED_VERSION".to_string(),
        make_string_value(libxml2_sys::LIBXML_DOTTED_VERSION_TEXT.as_bytes()),
    ));
    constant_items.push((
        "LIBXML_LOADED_VERSION".to_string(),
        make_string_value(libxml2_sys::LIBXML_VERSION_NUMBER.to_string().as_bytes()),
    ));
}

/// php-src's `php_libxml_error_level`: where a message came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageKind {
    /// `php_libxml_error_handler()`: no parser context.
    Generic = 0,
    /// `php_libxml_ctx_error()`.
    ContextError = 1,
    /// `php_libxml_ctx_warning()`.
    ContextWarning = 2,
}

/// One entry of the error list (a copy of libxml2's `xmlError`).
#[derive(Debug, Clone, Default)]
pub struct LibxmlErrorRecord {
    pub error_level: i64,
    pub error_code: i64,
    pub column_number: i64,
    pub message_bytes: Option<Vec<u8>>,
    pub file_bytes: Option<Vec<u8>>,
    pub line_number: i64,
}

/// The extension's state in one request (php-src's libxml globals).
#[derive(Default)]
pub struct LibxmlState {
    /// Whether this request's state has been set up on libxml2.
    is_prepared: bool,
    /// The message being put together until its newline.
    error_buffer: Vec<u8>,
    /// The errors kept while internal errors are on.
    error_list: Option<Vec<LibxmlErrorRecord>>,
    stream_context: Option<PhpValue>,
    entity_loader_callback: Option<PhpValue>,
    entity_loader_disabled: bool,
    /// An exception PHP code called from a libxml2 callback threw, which
    /// the running handler throws once libxml2 returns.
    pending_callback_error: Option<NativeError>,
}

/// The extension's state.
pub fn read_libxml_state(native_context: &mut dyn NativeContext) -> &mut LibxmlState {
    native_context
        .get_extension_state()
        .get_state::<LibxmlState>()
}

thread_local! {
    /// The contexts of the handlers running libxml2 code, innermost last.
    static ACTIVE_CONTEXT_STACK: RefCell<Vec<*mut (dyn NativeContext + 'static)>> =
        const { RefCell::new(Vec::new()) };
    /// Whether libxml2's thread state points at nphp's callbacks.
    static IS_THREAD_PREPARED: Cell<bool> = const { Cell::new(false) };
}

/// libxml2's own external entity loader, which nphp's calls when no PHP
/// code runs or no user loader is set.
static DEFAULT_ENTITY_LOADER: OnceLock<usize> = OnceLock::new();

/// Pops the context again even when the operation panics.
struct ActiveContextGuard;

impl Drop for ActiveContextGuard {
    fn drop(&mut self) {
        ACTIVE_CONTEXT_STACK.with(|context_stack| {
            context_stack.borrow_mut().pop();
        });
    }
}

/// Runs libxml2 code for the handler that owns `native_context`: the
/// callbacks libxml2 makes meanwhile (errors, file reads, the entity
/// loader) use it. The operation must not keep anything from the context.
pub fn run_libxml_operation<ResultType>(
    native_context: &mut dyn NativeContext,
    libxml_operation: impl FnOnce() -> ResultType,
) -> ResultType {
    prepare_libxml(native_context);
    let context_pointer: *mut (dyn NativeContext + '_) = native_context;
    // SAFETY: the pointer is only used while this function runs, by the
    // callbacks libxml2 makes from inside `libxml_operation`, while the
    // caller can't use the context (it lent it to this function).
    let context_pointer: *mut (dyn NativeContext + 'static) =
        unsafe { std::mem::transmute(context_pointer) };
    ACTIVE_CONTEXT_STACK.with(|context_stack| context_stack.borrow_mut().push(context_pointer));
    let _context_guard = ActiveContextGuard;
    libxml_operation()
}

/// Runs `context_operation` on the context of the handler running libxml2
/// code; `None` when none runs any.
pub fn with_active_context<ResultType>(
    context_operation: impl FnOnce(&mut dyn NativeContext) -> ResultType,
) -> Option<ResultType> {
    let context_pointer =
        ACTIVE_CONTEXT_STACK.with(|context_stack| context_stack.borrow().last().copied())?;
    // SAFETY: the pointer was pushed by `run_libxml_operation`, which is
    // still running further up this thread's stack.
    Some(context_operation(unsafe { &mut *context_pointer }))
}

/// Points libxml2 at nphp's callbacks (once per thread) and at this
/// request's settings.
pub fn prepare_libxml(native_context: &mut dyn NativeContext) {
    if !IS_THREAD_PREPARED.with(Cell::get) {
        IS_THREAD_PREPARED.with(|is_prepared| is_prepared.set(true));
        // SAFETY: plain libxml2 set-up calls with callbacks that live as
        // long as the program.
        unsafe {
            libxml2_sys::xmlInitParser();
            libxml2_sys::nphp_libxml_set_message_receiver(Some(receive_libxml_message));
            libxml2_sys::nphp_libxml_install_generic_handler(1);
            libxml2_sys::xmlParserInputBufferCreateFilenameDefault(Some(
                create_input_buffer_from_filename,
            ));
            libxml2_sys::xmlOutputBufferCreateFilenameDefault(Some(
                create_output_buffer_from_filename,
            ));
        }
        DEFAULT_ENTITY_LOADER.get_or_init(|| {
            // SAFETY: reads and replaces libxml2's process-wide loader once.
            unsafe {
                let default_loader = libxml2_sys::xmlGetExternalEntityLoader();
                libxml2_sys::xmlSetExternalEntityLoader(Some(load_external_entity));
                default_loader.map_or(0, |loader_function| loader_function as usize)
            }
        });
    }
    let libxml_state = read_libxml_state(native_context);
    if !libxml_state.is_prepared {
        libxml_state.is_prepared = true;
        // A new request starts with libxml2's last error cleared, as
        // php-src's post-deactivate hook leaves it.
        // SAFETY: plain libxml2 call.
        unsafe { libxml2_sys::xmlResetLastError() };
    }
    let uses_internal_errors = libxml_state.error_list.is_some();
    // SAFETY: plain libxml2 call; the handler lives as long as the
    // program.
    unsafe {
        libxml2_sys::xmlSetStructuredErrorFunc(
            std::ptr::null_mut(),
            if uses_internal_errors {
                Some(receive_structured_error)
            } else {
                None
            },
        );
    }
}

/// Whether internal errors are on (php-src's
/// `php_libxml_uses_internal_errors()`).
pub fn uses_internal_errors(native_context: &mut dyn NativeContext) -> bool {
    read_libxml_state(native_context).error_list.is_some()
}

/// Keeps an exception PHP code threw inside a libxml2 callback.
pub fn keep_callback_error(native_context: &mut dyn NativeContext, native_error: NativeError) {
    let libxml_state = read_libxml_state(native_context);
    if libxml_state.pending_callback_error.is_none() {
        libxml_state.pending_callback_error = Some(native_error);
    }
}

/// The exception PHP code threw inside a libxml2 callback, if any: the
/// handler throws it.
pub fn take_callback_error(native_context: &mut dyn NativeContext) -> Option<NativeError> {
    read_libxml_state(native_context)
        .pending_callback_error
        .take()
}

/// Whether an exception is waiting to be thrown (php-src's
/// `EG(exception)`), which silences further warnings.
pub fn has_pending_exception(native_context: &mut dyn NativeContext) -> bool {
    read_libxml_state(native_context)
        .pending_callback_error
        .is_some()
}

/// php-src's `php_libxml_ctx_error()`, `php_libxml_ctx_warning()` and
/// `php_libxml_error_handler()` for a message nphp makes itself; the
/// parser context may be null. Must run inside [`run_libxml_operation`].
///
/// # Safety
/// `parser_context` is NULL or a live parser context.
pub unsafe fn report_message(
    message_kind: MessageKind,
    parser_context: *mut c_void,
    message_text: &[u8],
) {
    let message_text = CString::new(
        message_text
            .iter()
            .copied()
            .filter(|message_byte| *message_byte != 0)
            .collect::<Vec<u8>>(),
    )
    .unwrap_or_default();
    // SAFETY: the shim formats the NUL-terminated text with "%s".
    unsafe {
        libxml2_sys::nphp_libxml_report_text(
            message_kind as c_int,
            parser_context,
            message_text.as_ptr(),
        );
    }
}

/// php-src's `php_libxml_issue_error()`: into the error list with
/// internal errors on, else a warning (or `diagnostic_level`).
pub fn issue_libxml_error(native_context: &mut dyn NativeContext, message_text: &str) {
    let libxml_state = read_libxml_state(native_context);
    if let Some(error_list) = &mut libxml_state.error_list {
        error_list.push(LibxmlErrorRecord {
            error_level: libxml2_sys::XML_ERR_ERROR as i64,
            error_code: libxml2_sys::XML_ERR_INTERNAL_ERROR as i64,
            column_number: 0,
            message_bytes: Some(message_text.as_bytes().to_vec()),
            file_bytes: None,
            line_number: 0,
        });
    } else {
        native_context.report_warning(message_text);
    }
}

/// php-src's `php_libxml_disable_entity_loader()`: the old setting.
pub fn set_entity_loader_disabled(
    native_context: &mut dyn NativeContext,
    is_disabled: bool,
) -> bool {
    let libxml_state = read_libxml_state(native_context);
    std::mem::replace(&mut libxml_state.entity_loader_disabled, is_disabled)
}

/// php-src's `php_libxml_switch_context()`: sets the stream context
/// libxml2's file access uses, returning the old one.
pub fn switch_stream_context(
    native_context: &mut dyn NativeContext,
    new_context: Option<PhpValue>,
) -> Option<PhpValue> {
    let libxml_state = read_libxml_state(native_context);
    std::mem::replace(&mut libxml_state.stream_context, new_context)
}

/// The value of an attribute (php-src's `php_libxml_attr_value()`).
///
/// # Safety
/// `attribute_pointer` is a live attribute.
pub unsafe fn read_attribute_value(attribute_pointer: *const libxml2_sys::xmlAttr) -> Vec<u8> {
    // SAFETY: as the caller promises.
    unsafe {
        let first_child = (*attribute_pointer).children;
        if first_child.is_null() {
            return Vec::new();
        }
        if (*first_child).type_ == libxml2_sys::XML_TEXT_NODE && (*first_child).next.is_null() {
            return libxml2_sys::read_xml_bytes((*first_child).content).to_vec();
        }
        libxml2_sys::take_xml_string(libxml2_sys::xmlNodeGetContent(
            attribute_pointer.cast::<xmlNode>(),
        ))
        .unwrap_or_default()
    }
}

/// The bytes of a C string; empty for NULL.
///
/// # Safety
/// `text_pointer` is NULL or a NUL-terminated string.
pub unsafe fn read_c_bytes<'text>(text_pointer: *const c_char) -> &'text [u8] {
    if text_pointer.is_null() {
        return &[];
    }
    // SAFETY: as the caller promises.
    unsafe { CStr::from_ptr(text_pointer).to_bytes() }
}

/// A NUL-terminated copy of `text_bytes`, cut at an inner NUL byte.
pub fn make_c_string(text_bytes: &[u8]) -> CString {
    let text_end = text_bytes
        .iter()
        .position(|text_byte| *text_byte == 0)
        .unwrap_or(text_bytes.len());
    CString::new(&text_bytes[..text_end]).unwrap_or_default()
}

// ---- messages ----

/// The shim's receiver of every formatted message (php-src's
/// `php_libxml_internal_error_handler_ex()`).
unsafe extern "C" fn receive_libxml_message(
    message_origin: *const libxml2_sys::nphp_message_origin,
    message_text: *const c_char,
    message_length: usize,
) {
    // SAFETY: the shim passes a valid origin and `message_length` bytes.
    let (message_origin, message_bytes) = unsafe {
        (
            &*message_origin,
            std::slice::from_raw_parts(message_text.cast::<u8>(), message_length),
        )
    };
    with_active_context(|native_context| {
        handle_libxml_message(native_context, message_origin, message_bytes);
    });
}

fn handle_libxml_message(
    native_context: &mut dyn NativeContext,
    message_origin: &libxml2_sys::nphp_message_origin,
    message_bytes: &[u8],
) {
    // php-src turns the trailing newlines into NUL bytes and appends the
    // whole buffer, so the message stops at the first of them.
    let mut chunk_bytes = message_bytes.to_vec();
    let mut has_output = false;
    let mut byte_index = chunk_bytes.len();
    while byte_index > 0 && chunk_bytes[byte_index - 1] == b'\n' {
        byte_index -= 1;
        chunk_bytes[byte_index] = 0;
        has_output = true;
    }
    let libxml_state = read_libxml_state(native_context);
    libxml_state.error_buffer.extend_from_slice(&chunk_bytes);
    if !has_output {
        return;
    }
    let buffer_bytes = std::mem::take(&mut libxml_state.error_buffer);
    let message_end = buffer_bytes
        .iter()
        .position(|buffer_byte| *buffer_byte == 0)
        .unwrap_or(buffer_bytes.len());
    let message_bytes = &buffer_bytes[..message_end];
    let (line_number, column_number) = if message_origin.message_kind != 0 {
        (message_origin.input_line, message_origin.input_column)
    } else {
        (0, 0)
    };
    if let Some(error_list) = &mut libxml_state.error_list {
        error_list.push(LibxmlErrorRecord {
            error_level: libxml2_sys::XML_ERR_ERROR as i64,
            error_code: libxml2_sys::XML_ERR_INTERNAL_ERROR as i64,
            column_number: column_number as i64,
            message_bytes: Some(message_bytes.to_vec()),
            file_bytes: None,
            line_number: line_number as i64,
        });
        return;
    }
    if libxml_state.pending_callback_error.is_some() {
        return;
    }
    let message_text = String::from_utf8_lossy(message_bytes).into_owned();
    match message_origin.message_kind {
        1 | 2 if message_origin.has_input != 0 => {
            // SAFETY: the shim passes the input's file name or NULL.
            let input_filename = unsafe { read_c_bytes(message_origin.input_filename) };
            let full_text = if message_origin.input_filename.is_null() {
                format!("{message_text} in Entity, line: {line_number}")
            } else {
                format!(
                    "{message_text} in {}, line: {line_number}",
                    String::from_utf8_lossy(input_filename)
                )
            };
            if message_origin.message_kind == 1 {
                native_context.report_warning(&full_text);
            } else {
                native_context.report_notice(&full_text);
            }
        }
        _ => native_context.report_warning(&message_text),
    }
}

/// php-src's `php_libxml_structured_error_handler()`: keeps a copy of
/// the error.
unsafe extern "C" fn receive_structured_error(
    _user_data: *mut c_void,
    error_pointer: *const libxml2_sys::xmlError,
) {
    if error_pointer.is_null() {
        return;
    }
    // SAFETY: libxml2 passes a valid error.
    let error_record = unsafe { copy_error_record(&*error_pointer) };
    with_active_context(|native_context| {
        if let Some(error_list) = &mut read_libxml_state(native_context).error_list {
            error_list.push(error_record);
        }
    });
}

/// # Safety
/// The error's strings are NULL or NUL-terminated.
unsafe fn copy_error_record(libxml_error: &libxml2_sys::xmlError) -> LibxmlErrorRecord {
    // SAFETY: as the caller promises.
    unsafe {
        LibxmlErrorRecord {
            error_level: libxml_error.level as i64,
            error_code: libxml_error.code as i64,
            column_number: libxml_error.int2 as i64,
            message_bytes: (!libxml_error.message.is_null())
                .then(|| read_c_bytes(libxml_error.message).to_vec()),
            file_bytes: (!libxml_error.file.is_null())
                .then(|| read_c_bytes(libxml_error.file).to_vec()),
            line_number: libxml_error.line as i64,
        }
    }
}

// ---- file access through streams ----

/// An open stream libxml2 reads or writes.
struct StreamBridge {
    resource_handle: ResourceHandle,
    php_stream: Rc<PhpStream>,
}

/// php-src's `php_libxml_streams_IO_open_wrapper()`.
fn open_stream_bridge(
    native_context: &mut dyn NativeContext,
    file_name: &[u8],
    mode_text: &[u8],
    is_read_only: bool,
) -> Option<Box<StreamBridge>> {
    if file_name
        .windows(3)
        .any(|byte_window| byte_window == b"%00")
    {
        native_context.report_warning("URI must not contain percent-encoded NUL bytes");
        return None;
    }
    let file_name_c = make_c_string(file_name);
    // SAFETY: plain libxml2 URI calls on a NUL-terminated string.
    let resolved_path = unsafe {
        let parsed_uri = libxml2_sys::xmlParseURI(file_name_c.as_ptr());
        let should_unescape = !parsed_uri.is_null()
            && ((*parsed_uri).scheme.is_null()
                || read_c_bytes((*parsed_uri).scheme).starts_with(b"file"));
        let resolved_path = if should_unescape {
            let unescaped_pointer =
                libxml2_sys::xmlURIUnescapeString(file_name_c.as_ptr(), 0, std::ptr::null_mut());
            libxml2_sys::take_xml_string(unescaped_pointer.cast())
        } else {
            Some(file_name.to_vec())
        };
        if !parsed_uri.is_null() {
            libxml2_sys::xmlFreeURI(parsed_uri);
        }
        resolved_path
    }?;
    // php-src only fails here when the wrapper can stat and the file
    // isn't there, so that a missing DTD makes no warning.
    if is_read_only && !check_path_present(native_context, &resolved_path) {
        return None;
    }
    let stream_context = read_stream_context(native_context);
    let open_flag = StreamOpenFlag {
        report_errors: true,
        ..StreamOpenFlag::default()
    };
    let resource_handle = match php_stream::open_stream(
        native_context,
        &resolved_path,
        mode_text,
        open_flag,
        Some(stream_context),
    ) {
        Ok(Some(resource_handle)) => resource_handle,
        Ok(None) => return None,
        Err(native_error) => {
            keep_callback_error(native_context, native_error);
            return None;
        }
    };
    let php_stream = PhpStream::find_resource_stream(&resource_handle)?;
    Some(Box::new(StreamBridge {
        resource_handle,
        php_stream,
    }))
}

/// The quiet `url_stat` check of php-src's open wrapper: plain files and
/// user wrappers can stat; the other wrappers find out by opening.
fn check_path_present(native_context: &mut dyn NativeContext, resolved_path: &[u8]) -> bool {
    if let Some((wrapper_class, open_path)) =
        php_stream::find_user_wrapper(native_context, resolved_path)
    {
        return php_stream::stat_user_path(
            native_context,
            &wrapper_class,
            [resolved_path, &open_path],
            2,
        )
        .is_some();
    }
    let plain_path =
        if resolved_path.len() >= 7 && resolved_path[..7].eq_ignore_ascii_case(b"file://") {
            &resolved_path[7..]
        } else if php_stream::has_wrapper_scheme(resolved_path) {
            return true;
        } else {
            resolved_path
        };
    if plain_path.is_empty() {
        return true;
    }
    native_context
        .get_file_access()
        .is_path_present(&php_stream::make_os_path(plain_path))
}

/// php-src's `php_libxml_get_stream_context()`: the context set with
/// `libxml_set_streams_context()`, or the default one.
fn read_stream_context(native_context: &mut dyn NativeContext) -> ResourceHandle {
    if let Some(PhpValue::Resource(resource_handle)) =
        read_libxml_state(native_context).stream_context.clone()
    {
        return resource_handle;
    }
    php_stream::ensure_default_context(native_context)
}

unsafe extern "C" fn read_stream_bytes(
    bridge_pointer: *mut c_void,
    read_buffer: *mut c_char,
    buffer_length: c_int,
) -> c_int {
    // SAFETY: the pointer is the bridge this module made.
    let stream_bridge = unsafe { &*bridge_pointer.cast::<StreamBridge>() };
    let read_result = with_active_context(|native_context| {
        stream_bridge
            .php_stream
            .read_bytes(native_context, buffer_length.max(0) as usize)
    })
    .flatten();
    match read_result {
        Some(read_bytes) => {
            let copied_length = read_bytes.len().min(buffer_length.max(0) as usize);
            // SAFETY: libxml2 gives a buffer of `buffer_length` bytes.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    read_bytes.as_ptr(),
                    read_buffer.cast::<u8>(),
                    copied_length,
                );
            }
            copied_length as c_int
        }
        None => -1,
    }
}

unsafe extern "C" fn write_stream_bytes(
    bridge_pointer: *mut c_void,
    written_buffer: *const c_char,
    buffer_length: c_int,
) -> c_int {
    // SAFETY: the pointer is the bridge this module made, and libxml2
    // gives `buffer_length` readable bytes.
    let (stream_bridge, written_bytes) = unsafe {
        (
            &*bridge_pointer.cast::<StreamBridge>(),
            std::slice::from_raw_parts(written_buffer.cast::<u8>(), buffer_length.max(0) as usize),
        )
    };
    with_active_context(|native_context| {
        stream_bridge
            .php_stream
            .write_bytes(native_context, written_bytes)
    })
    .flatten()
    .map_or(-1, |written_count| written_count as c_int)
}

unsafe extern "C" fn close_stream_bridge(bridge_pointer: *mut c_void) -> c_int {
    // SAFETY: the pointer is the bridge this module made, closed once.
    let stream_bridge = unsafe { Box::from_raw(bridge_pointer.cast::<StreamBridge>()) };
    with_active_context(|native_context| {
        php_stream::close_stream_resource(native_context, &stream_bridge.resource_handle);
    });
    0
}

/// php-src's `php_libxml_input_buffer_create_filename()`.
unsafe extern "C" fn create_input_buffer_from_filename(
    uri_text: *const c_char,
    char_encoding: c_int,
) -> *mut libxml2_sys::xmlParserInputBuffer {
    if uri_text.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: libxml2 passes a NUL-terminated URI.
    let uri_bytes = unsafe { read_c_bytes(uri_text) }.to_vec();
    let stream_bridge = with_active_context(|native_context| {
        if read_libxml_state(native_context).entity_loader_disabled {
            return None;
        }
        open_stream_bridge(native_context, &uri_bytes, b"rb", true)
    })
    .flatten();
    let Some(stream_bridge) = stream_bridge else {
        return std::ptr::null_mut();
    };
    let bridge_pointer = Box::into_raw(stream_bridge).cast::<c_void>();
    // SAFETY: the callbacks own the bridge from here on.
    let input_buffer = unsafe {
        libxml2_sys::xmlParserInputBufferCreateIO(
            Some(read_stream_bytes),
            Some(close_stream_bridge),
            bridge_pointer,
            char_encoding,
        )
    };
    if input_buffer.is_null() {
        // SAFETY: libxml2 didn't take the bridge.
        unsafe { close_stream_bridge(bridge_pointer) };
    }
    input_buffer
}

/// php-src's `php_libxml_output_buffer_create_filename()`.
unsafe extern "C" fn create_output_buffer_from_filename(
    uri_text: *const c_char,
    char_encoder: *mut libxml2_sys::xmlCharEncodingHandler,
    _compression_level: c_int,
) -> *mut libxml2_sys::xmlOutputBuffer {
    let close_encoder = || {
        if !char_encoder.is_null() {
            // SAFETY: the encoder is ours to close when this fails.
            unsafe { libxml2_sys::xmlCharEncCloseFunc(char_encoder) };
        }
    };
    if uri_text.is_null() {
        close_encoder();
        return std::ptr::null_mut();
    }
    // SAFETY: libxml2 passes a NUL-terminated URI.
    let uri_bytes = unsafe { read_c_bytes(uri_text) }.to_vec();
    let stream_bridge = with_active_context(|native_context| {
        if uri_bytes
            .windows(3)
            .any(|byte_window| byte_window == b"%00")
        {
            native_context.report_warning("URI must not contain percent-encoded NUL bytes");
            return None;
        }
        // SAFETY: plain libxml2 URI calls on NUL-terminated strings.
        let unescaped_path = unsafe {
            let parsed_uri = libxml2_sys::xmlParseURI(uri_text);
            let mut unescaped_path = None;
            if !parsed_uri.is_null() {
                if !(*parsed_uri).scheme.is_null() {
                    unescaped_path = libxml2_sys::take_xml_string(
                        libxml2_sys::xmlURIUnescapeString(uri_text, 0, std::ptr::null_mut()).cast(),
                    );
                }
                libxml2_sys::xmlFreeURI(parsed_uri);
            }
            unescaped_path
        };
        if let Some(unescaped_path) = unescaped_path
            && let Some(stream_bridge) =
                open_stream_bridge(native_context, &unescaped_path, b"wb", false)
        {
            return Some(stream_bridge);
        }
        open_stream_bridge(native_context, &uri_bytes, b"wb", false)
    })
    .flatten();
    let Some(stream_bridge) = stream_bridge else {
        close_encoder();
        return std::ptr::null_mut();
    };
    let bridge_pointer = Box::into_raw(stream_bridge).cast::<c_void>();
    // SAFETY: the callbacks own the bridge from here on.
    let output_buffer = unsafe {
        libxml2_sys::xmlOutputBufferCreateIO(
            Some(write_stream_bytes),
            Some(close_stream_bridge),
            bridge_pointer,
            char_encoder,
        )
    };
    if output_buffer.is_null() {
        // SAFETY: libxml2 didn't take the bridge.
        unsafe { close_stream_bridge(bridge_pointer) };
        close_encoder();
    }
    output_buffer
}

// ---- the external entity loader ----

fn call_default_entity_loader(
    url_text: *const c_char,
    id_text: *const c_char,
    parser_context: *mut libxml2_sys::xmlParserCtxt,
) -> *mut libxml2_sys::xmlParserInput {
    let Some(&loader_address) = DEFAULT_ENTITY_LOADER.get() else {
        return std::ptr::null_mut();
    };
    if loader_address == 0 {
        return std::ptr::null_mut();
    }
    // SAFETY: the address is libxml2's own loader, saved at start-up.
    unsafe {
        let default_loader: libxml2_sys::xmlExternalEntityLoader =
            std::mem::transmute(loader_address);
        default_loader(url_text, id_text, parser_context)
    }
}

/// php-src's `php_libxml_pre_ext_ent_loader()` and
/// `php_libxml_external_entity_loader()`.
unsafe extern "C" fn load_external_entity(
    url_text: *const c_char,
    id_text: *const c_char,
    parser_context: *mut libxml2_sys::xmlParserCtxt,
) -> *mut libxml2_sys::xmlParserInput {
    let user_loader = with_active_context(|native_context| {
        read_libxml_state(native_context)
            .entity_loader_callback
            .clone()
    });
    let Some(Some(loader_callback)) = user_loader else {
        return call_default_entity_loader(url_text, id_text, parser_context);
    };
    with_active_context(|native_context| {
        run_user_entity_loader(
            native_context,
            &loader_callback,
            url_text,
            id_text,
            parser_context,
        )
    })
    .unwrap_or(std::ptr::null_mut())
}

fn run_user_entity_loader(
    native_context: &mut dyn NativeContext,
    loader_callback: &PhpValue,
    url_text: *const c_char,
    id_text: *const c_char,
    parser_context: *mut libxml2_sys::xmlParserCtxt,
) -> *mut libxml2_sys::xmlParserInput {
    // SAFETY: libxml2 passes NUL-terminated strings or NULL.
    let make_nullable = |text_pointer: *const c_char| {
        if text_pointer.is_null() {
            PhpValue::Null
        } else {
            make_string_value(unsafe { read_c_bytes(text_pointer) })
        }
    };
    let id_value = make_nullable(id_text);
    let url_value = make_nullable(url_text);
    let mut context_array = PhpArray::create_empty();
    for (field_index, field_name) in ["directory", "intSubName", "extSubURI", "extSubSystem"]
        .iter()
        .enumerate()
    {
        // SAFETY: the shim reads the parser context's fields.
        let field_pointer =
            unsafe { libxml2_sys::nphp_parser_get_field(parser_context, field_index as c_int) };
        context_array.set_value(
            ArrayKey::String(PhpString::from(*field_name)),
            make_nullable(field_pointer),
        );
    }
    let call_result = native_context.call_value(
        loader_callback,
        vec![id_value, url_value, PhpValue::Array(context_array)],
    );
    let mut resource_path: Option<Vec<u8>> = None;
    let mut parser_input: *mut libxml2_sys::xmlParserInput = std::ptr::null_mut();
    match call_result {
        Err(native_error) => {
            keep_callback_error(native_context, native_error);
            let loader_name = describe_callable_name(loader_callback);
            unsafe {
                report_message(
                    MessageKind::ContextError,
                    parser_context.cast(),
                    format!("Call to user entity loader callback '{loader_name}' has failed")
                        .as_bytes(),
                )
            };
        }
        Ok(returned_value) => match returned_value.resolve_reference() {
            PhpValue::String(path_text) => {
                resource_path = Some(path_text.get_byte_slice().to_vec())
            }
            PhpValue::Resource(resource_handle) => {
                match PhpStream::find_resource_stream(&resource_handle) {
                    None => {
                        let loader_name = describe_callable_name(loader_callback);
                        let function_name = native_context.get_function_name();
                        keep_callback_error(
                            native_context,
                            NativeError::create_type_error(format!(
                                "{function_name}(): The user entity loader callback \"{loader_name}\" has returned a resource, but it is not a stream"
                            )),
                        );
                    }
                    Some(php_stream) => {
                        let bridge_pointer = Box::into_raw(Box::new(StreamBridge {
                            resource_handle: resource_handle.clone(),
                            php_stream,
                        }))
                        .cast::<c_void>();
                        // SAFETY: the callbacks own the bridge from here on.
                        unsafe {
                            let input_buffer = libxml2_sys::xmlParserInputBufferCreateIO(
                                Some(read_stream_bytes),
                                Some(close_stream_bridge),
                                bridge_pointer,
                                libxml2_sys::XML_CHAR_ENCODING_NONE,
                            );
                            if input_buffer.is_null() {
                                report_message(
                                    MessageKind::ContextError,
                                    parser_context.cast(),
                                    b"Could not allocate parser input buffer",
                                );
                            } else {
                                parser_input = libxml2_sys::xmlNewIOInputStream(
                                    parser_context,
                                    input_buffer,
                                    libxml2_sys::XML_CHAR_ENCODING_NONE,
                                );
                                if parser_input.is_null() {
                                    libxml2_sys::xmlFreeParserInputBuffer(input_buffer);
                                }
                            }
                        }
                    }
                }
            }
            PhpValue::Null => {}
            other_value => match native_context.convert_to_string(&other_value) {
                Ok(path_text) => resource_path = Some(path_text.get_byte_slice().to_vec()),
                Err(native_error) => keep_callback_error(native_context, native_error),
            },
        },
    }
    if parser_input.is_null() {
        match resource_path {
            None => {
                if id_text.is_null() {
                    unsafe {
                        report_message(
                        MessageKind::ContextError,
                        parser_context.cast(),
                        b"Failed to load external entity because the resolver function returned null\n",
                    )
                    };
                } else {
                    // SAFETY: checked non-null above.
                    let id_bytes = unsafe { read_c_bytes(id_text) };
                    let mut message_bytes = b"Failed to load external entity \"".to_vec();
                    message_bytes.extend_from_slice(id_bytes);
                    message_bytes.extend_from_slice(b"\"\n");
                    unsafe {
                        report_message(
                            MessageKind::ContextError,
                            parser_context.cast(),
                            &message_bytes,
                        )
                    };
                }
            }
            Some(resource_path) => {
                let resource_path = make_c_string(&resource_path);
                // SAFETY: plain libxml2 call.
                parser_input = unsafe {
                    libxml2_sys::xmlNewInputFromFile(parser_context, resource_path.as_ptr())
                };
            }
        }
    }
    parser_input
}

/// The name php-src's `zend_get_callable_name()` gives a callable in
/// messages.
fn describe_callable_name(callable_value: &PhpValue) -> String {
    match callable_value.resolve_reference() {
        PhpValue::String(function_name) => function_name.convert_to_lossy_text(),
        PhpValue::Array(callable_array) => {
            let mut name_parts = Vec::new();
            for (_, part_value) in callable_array.iterate_entry_items() {
                match part_value.resolve_reference() {
                    PhpValue::Object(object_handle) => {
                        name_parts.push(object_handle.get_display_class_name())
                    }
                    PhpValue::String(part_text) => {
                        name_parts.push(part_text.convert_to_lossy_text())
                    }
                    _ => {}
                }
            }
            name_parts.join("::")
        }
        PhpValue::Object(object_handle) => {
            let class_name = object_handle.get_display_class_name();
            if class_name == "Closure" {
                "{closure}".to_string()
            } else {
                format!("{class_name}::__invoke")
            }
        }
        _ => String::new(),
    }
}

// ---- the PHP functions ----

fn run_set_streams_context(native_context: &mut dyn NativeContext) -> NativeResult {
    let context_value = native_context.read_argument(0).resolve_reference();
    if !matches!(context_value, PhpValue::Resource(_)) {
        return Err(php_stream::create_resource_type_error(
            native_context,
            0,
            "context",
            &context_value,
        ));
    }
    if let Some(resource_handle) = php_stream::read_context_argument(native_context, 0, false)? {
        read_libxml_state(native_context).stream_context =
            Some(PhpValue::Resource(resource_handle));
    }
    Ok(PhpValue::Null)
}

fn run_use_internal_errors(native_context: &mut dyn NativeContext) -> NativeResult {
    prepare_libxml(native_context);
    let use_errors = native_context.read_argument(0).resolve_reference();
    let libxml_state = read_libxml_state(native_context);
    let old_setting = libxml_state.error_list.is_some();
    match use_errors {
        PhpValue::Null => return Ok(PhpValue::Bool(old_setting)),
        PhpValue::Bool(false) => libxml_state.error_list = None,
        _ => {
            if libxml_state.error_list.is_none() {
                libxml_state.error_list = Some(Vec::new());
            }
        }
    }
    prepare_libxml(native_context);
    Ok(PhpValue::Bool(old_setting))
}

/// php-src's `php_libxml_create_error_object()`.
fn create_error_object(
    native_context: &mut dyn NativeContext,
    error_record: &LibxmlErrorRecord,
) -> NativeResult {
    let error_object = native_context.create_bare_object("LibXMLError")?;
    let property_items: [(&str, PhpValue); 6] = [
        ("level", PhpValue::Int(error_record.error_level)),
        ("code", PhpValue::Int(error_record.error_code)),
        ("column", PhpValue::Int(error_record.column_number)),
        (
            "message",
            make_string_value(error_record.message_bytes.as_deref().unwrap_or_default()),
        ),
        (
            "file",
            make_string_value(error_record.file_bytes.as_deref().unwrap_or_default()),
        ),
        ("line", PhpValue::Int(error_record.line_number)),
    ];
    for (property_name, property_value) in property_items {
        error_object.write_property(PhpString::from(property_name), property_value);
    }
    Ok(PhpValue::Object(error_object))
}

fn run_get_last_error(native_context: &mut dyn NativeContext) -> NativeResult {
    prepare_libxml(native_context);
    let last_record = match &read_libxml_state(native_context).error_list {
        Some(error_list) => error_list.last().cloned(),
        None => {
            // SAFETY: libxml2's last error of this thread, or NULL.
            unsafe {
                let last_error = libxml2_sys::xmlGetLastError();
                (!last_error.is_null()).then(|| copy_error_record(&*last_error))
            }
        }
    };
    match last_record {
        Some(error_record) => create_error_object(native_context, &error_record),
        None => Ok(PhpValue::Bool(false)),
    }
}

fn run_get_errors(native_context: &mut dyn NativeContext) -> NativeResult {
    let record_items = read_libxml_state(native_context).error_list.clone();
    let mut error_array = PhpArray::create_empty();
    for error_record in record_items.unwrap_or_default() {
        let error_object = create_error_object(native_context, &error_record)?;
        let _ = error_array.push_value(error_object);
    }
    Ok(PhpValue::Array(error_array))
}

fn run_clear_errors(native_context: &mut dyn NativeContext) -> NativeResult {
    prepare_libxml(native_context);
    // SAFETY: plain libxml2 call.
    unsafe { libxml2_sys::xmlResetLastError() };
    if let Some(error_list) = &mut read_libxml_state(native_context).error_list {
        error_list.clear();
    }
    Ok(PhpValue::Null)
}

fn run_disable_entity_loader(native_context: &mut dyn NativeContext) -> NativeResult {
    let is_disabled = if native_context.is_argument_passed(0) {
        native_context.read_bool_argument(0)
    } else {
        true
    };
    Ok(PhpValue::Bool(set_entity_loader_disabled(
        native_context,
        is_disabled,
    )))
}

fn run_set_external_entity_loader(native_context: &mut dyn NativeContext) -> NativeResult {
    let resolver_value = native_context.read_argument(0).resolve_reference();
    read_libxml_state(native_context).entity_loader_callback = match resolver_value {
        PhpValue::Null => None,
        callable_value => Some(callable_value),
    };
    Ok(PhpValue::Bool(true))
}

fn run_get_external_entity_loader(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(read_libxml_state(native_context)
        .entity_loader_callback
        .clone()
        .unwrap_or(PhpValue::Null))
}

/// The bytes of a libxml2 string as a PHP string value.
///
/// # Safety
/// `text_pointer` is NULL or a NUL-terminated string.
pub unsafe fn make_xml_string_value(text_pointer: *const xmlChar) -> PhpValue {
    // SAFETY: as the caller promises.
    make_string_value(unsafe { libxml2_sys::read_xml_bytes(text_pointer) })
}
