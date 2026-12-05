//! PHP's `xmlwriter` extension, ported from php-src's
//! `ext/xmlwriter/php_xmlwriter.c` (PHP 8.5.13) on libxml2's
//! `xmlTextWriter` (`nphp_libxml2_sys`).
//!
//! Each `xmlwriter_*()` function is also a method of `XMLWriter`: the
//! function takes the writer as its first argument, the method is called
//! on it. Both run the same handler, which finds the writer either way
//! ([`WriterCall`]). A writer writes to memory (`openMemory()`,
//! `toMemory()`), to a stream it is given (`toStream()`), or to a URI
//! (`openUri()`, `toUri()`), which libxml2 opens through the libxml
//! extension and so through nphp's streams.

use std::cell::RefCell;
use std::ffi::{CString, c_char, c_int, c_void};
use std::rc::Rc;

use nphp_ext_api::php_stream::{self, PhpStream};
use nphp_ext_api::{
    ExtensionModule, NativeClass, NativeContext, NativeContextShortcut, NativeError, NativeHandler,
    NativeResult, ObjectHandle, ObjectPayload, PhpString, PhpValue, ResourceHandle,
    make_string_value,
};
use nphp_ext_libxml::{
    make_c_string, run_libxml_operation, take_callback_error, with_active_context,
};
use nphp_libxml2_sys as libxml2_sys;
use nphp_libxml2_sys::{xmlChar, xmlTextWriter};

/// The `xmlwriter` extension.
pub static XMLWRITER_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "xmlwriter",
    extension_version: "8.5.13",
    stub_source: include_str!("xmlwriter.stub.php"),
    function_items: XMLWRITER_FUNCTION_ITEMS,
    method_items: XMLWRITER_METHOD_ITEMS,
    class_items: XMLWRITER_CLASS_ITEMS,
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

const WRITER_CLASS: &str = "XMLWriter";

const XMLWRITER_CLASS_ITEMS: &[NativeClass] = &[NativeClass {
    class_name: WRITER_CLASS,
    create_payload: Some(create_writer_payload),
}];

const XMLWRITER_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("xmlwriter_open_uri", run_open_uri),
    ("xmlwriter_open_memory", run_open_memory),
    ("xmlwriter_set_indent", run_set_indent),
    ("xmlwriter_set_indent_string", run_set_indent_string),
    ("xmlwriter_start_comment", run_start_comment),
    ("xmlwriter_end_comment", run_end_comment),
    ("xmlwriter_start_attribute", run_start_attribute),
    ("xmlwriter_end_attribute", run_end_attribute),
    ("xmlwriter_write_attribute", run_write_attribute),
    ("xmlwriter_start_attribute_ns", run_start_attribute_ns),
    ("xmlwriter_write_attribute_ns", run_write_attribute_ns),
    ("xmlwriter_start_element", run_start_element),
    ("xmlwriter_end_element", run_end_element),
    ("xmlwriter_full_end_element", run_full_end_element),
    ("xmlwriter_start_element_ns", run_start_element_ns),
    ("xmlwriter_write_element", run_write_element),
    ("xmlwriter_write_element_ns", run_write_element_ns),
    ("xmlwriter_start_pi", run_start_pi),
    ("xmlwriter_end_pi", run_end_pi),
    ("xmlwriter_write_pi", run_write_pi),
    ("xmlwriter_start_cdata", run_start_cdata),
    ("xmlwriter_end_cdata", run_end_cdata),
    ("xmlwriter_write_cdata", run_write_cdata),
    ("xmlwriter_text", run_write_text),
    ("xmlwriter_write_raw", run_write_raw),
    ("xmlwriter_start_document", run_start_document),
    ("xmlwriter_end_document", run_end_document),
    ("xmlwriter_write_comment", run_write_comment),
    ("xmlwriter_start_dtd", run_start_dtd),
    ("xmlwriter_end_dtd", run_end_dtd),
    ("xmlwriter_write_dtd", run_write_dtd),
    ("xmlwriter_start_dtd_element", run_start_dtd_element),
    ("xmlwriter_end_dtd_element", run_end_dtd_element),
    ("xmlwriter_write_dtd_element", run_write_dtd_element),
    ("xmlwriter_start_dtd_attlist", run_start_dtd_attlist),
    ("xmlwriter_end_dtd_attlist", run_end_dtd_attlist),
    ("xmlwriter_write_dtd_attlist", run_write_dtd_attlist),
    ("xmlwriter_start_dtd_entity", run_start_dtd_entity),
    ("xmlwriter_end_dtd_entity", run_end_dtd_entity),
    ("xmlwriter_write_dtd_entity", run_write_dtd_entity),
    ("xmlwriter_output_memory", run_output_memory),
    ("xmlwriter_flush", run_flush_writer),
];

const XMLWRITER_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    (WRITER_CLASS, "openUri", run_open_uri),
    (WRITER_CLASS, "toUri", run_to_uri),
    (WRITER_CLASS, "openMemory", run_open_memory),
    (WRITER_CLASS, "toMemory", run_to_memory),
    (WRITER_CLASS, "toStream", run_to_stream),
    (WRITER_CLASS, "setIndent", run_set_indent),
    (WRITER_CLASS, "setIndentString", run_set_indent_string),
    (WRITER_CLASS, "startComment", run_start_comment),
    (WRITER_CLASS, "endComment", run_end_comment),
    (WRITER_CLASS, "startAttribute", run_start_attribute),
    (WRITER_CLASS, "endAttribute", run_end_attribute),
    (WRITER_CLASS, "writeAttribute", run_write_attribute),
    (WRITER_CLASS, "startAttributeNs", run_start_attribute_ns),
    (WRITER_CLASS, "writeAttributeNs", run_write_attribute_ns),
    (WRITER_CLASS, "startElement", run_start_element),
    (WRITER_CLASS, "endElement", run_end_element),
    (WRITER_CLASS, "fullEndElement", run_full_end_element),
    (WRITER_CLASS, "startElementNs", run_start_element_ns),
    (WRITER_CLASS, "writeElement", run_write_element),
    (WRITER_CLASS, "writeElementNs", run_write_element_ns),
    (WRITER_CLASS, "startPi", run_start_pi),
    (WRITER_CLASS, "endPi", run_end_pi),
    (WRITER_CLASS, "writePi", run_write_pi),
    (WRITER_CLASS, "startCdata", run_start_cdata),
    (WRITER_CLASS, "endCdata", run_end_cdata),
    (WRITER_CLASS, "writeCdata", run_write_cdata),
    (WRITER_CLASS, "text", run_write_text),
    (WRITER_CLASS, "writeRaw", run_write_raw),
    (WRITER_CLASS, "startDocument", run_start_document),
    (WRITER_CLASS, "endDocument", run_end_document),
    (WRITER_CLASS, "writeComment", run_write_comment),
    (WRITER_CLASS, "startDtd", run_start_dtd),
    (WRITER_CLASS, "endDtd", run_end_dtd),
    (WRITER_CLASS, "writeDtd", run_write_dtd),
    (WRITER_CLASS, "startDtdElement", run_start_dtd_element),
    (WRITER_CLASS, "endDtdElement", run_end_dtd_element),
    (WRITER_CLASS, "writeDtdElement", run_write_dtd_element),
    (WRITER_CLASS, "startDtdAttlist", run_start_dtd_attlist),
    (WRITER_CLASS, "endDtdAttlist", run_end_dtd_attlist),
    (WRITER_CLASS, "writeDtdAttlist", run_write_dtd_attlist),
    (WRITER_CLASS, "startDtdEntity", run_start_dtd_entity),
    (WRITER_CLASS, "endDtdEntity", run_end_dtd_entity),
    (WRITER_CLASS, "writeDtdEntity", run_write_dtd_entity),
    (WRITER_CLASS, "outputMemory", run_output_memory),
    (WRITER_CLASS, "flush", run_flush_writer),
];

/// php-src's `MAXPATHLEN`.
const PATH_LENGTH_LIMIT: usize = 4096;

/// A libxml2 writer and, for one writing to memory, its output.
struct WriterHandle {
    writer_pointer: *mut xmlTextWriter,
    /// The bytes written so far, owned by the writer's output buffer
    /// (freed by its close callback when the writer is freed).
    memory_output: Option<*mut Vec<u8>>,
}

impl Drop for WriterHandle {
    fn drop(&mut self) {
        // SAFETY: the writer is owned here and freed once; freeing it
        // also frees its output buffer (and the memory output).
        unsafe { libxml2_sys::xmlFreeTextWriter(self.writer_pointer) };
    }
}

/// The Rust data of an `XMLWriter` (php-src's `ze_xmlwriter_object`): no
/// writer until one is opened.
struct WriterPayload {
    writer_state: RefCell<Option<WriterHandle>>,
}

impl ObjectPayload for WriterPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn is_uncloneable(&self) -> bool {
        true
    }
}

impl Drop for WriterPayload {
    /// php-src's `xmlwriter_object_dtor()`: the writer flushes what it
    /// holds as it is freed. A writer to a stream needs the engine for
    /// that, so one freed while no handler runs is freed once code can
    /// run again.
    fn drop(&mut self) {
        let Some(writer_handle) = self.writer_state.get_mut().take() else {
            return;
        };
        if writer_handle.memory_output.is_some() || with_active_context(|_| ()).is_some() {
            drop(writer_handle);
            return;
        }
        php_stream::defer_release_task(Box::new(move |native_context| {
            run_libxml_operation(native_context, || drop(writer_handle));
        }));
    }
}

fn create_writer_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(WriterPayload {
        writer_state: RefCell::new(None),
    })
}

/// The writer data of an object, if it is an `XMLWriter`.
fn read_writer_payload(object_handle: &ObjectHandle) -> Option<Rc<dyn ObjectPayload>> {
    object_handle
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<WriterPayload>())
}

fn downcast_writer_payload(native_payload: &Rc<dyn ObjectPayload>) -> &WriterPayload {
    native_payload
        .as_any()
        .downcast_ref::<WriterPayload>()
        .expect("read_writer_payload keeps only writer payloads")
}

/// Gives an object a new writer, freeing the old one.
fn store_writer_handle(
    native_context: &mut dyn NativeContext,
    writer_object: &ObjectHandle,
    writer_handle: WriterHandle,
) {
    let Some(native_payload) = read_writer_payload(writer_object) else {
        drop(writer_handle);
        return;
    };
    let old_handle = downcast_writer_payload(&native_payload)
        .writer_state
        .borrow_mut()
        .replace(writer_handle);
    // The old writer flushes what it holds as it goes.
    run_libxml_operation(native_context, || drop(old_handle));
}

/// One call of a writer function or method: the writer object, and where
/// the other arguments start (after the writer, for the function).
struct WriterCall {
    writer_object: ObjectHandle,
    argument_offset: usize,
    is_method_call: bool,
    /// The function's parameter names, the writer's included.
    parameter_name_items: &'static [&'static str],
}

impl WriterCall {
    /// The writer of a call (`$this`, or the function's first argument).
    fn begin_call(
        native_context: &mut dyn NativeContext,
        parameter_name_items: &'static [&'static str],
    ) -> Self {
        match native_context.get_this_object() {
            Some(this_object) => WriterCall {
                writer_object: this_object,
                argument_offset: 0,
                is_method_call: true,
                parameter_name_items,
            },
            None => {
                let writer_value = native_context.read_argument(0).resolve_reference();
                let PhpValue::Object(writer_object) = writer_value else {
                    unreachable!("the stub declares the writer as an XMLWriter");
                };
                WriterCall {
                    writer_object,
                    argument_offset: 1,
                    is_method_call: false,
                    parameter_name_items,
                }
            }
        }
    }

    /// A string argument, by its place among the method's parameters, as
    /// libxml2 reads it (up to a NUL byte).
    fn read_text(&self, native_context: &dyn NativeContext, method_index: usize) -> CString {
        let argument_text =
            native_context.read_string_argument(method_index + self.argument_offset);
        make_c_string(argument_text.get_byte_slice())
    }

    fn read_nullable_text(
        &self,
        native_context: &dyn NativeContext,
        method_index: usize,
    ) -> Option<CString> {
        native_context
            .read_optional_string_argument(method_index + self.argument_offset)
            .map(|argument_text| make_c_string(argument_text.get_byte_slice()))
    }

    fn read_bool(&self, native_context: &dyn NativeContext, method_index: usize) -> bool {
        native_context.read_bool_argument(method_index + self.argument_offset)
    }

    /// php-src's `XMLW_NAME_CHK`: `argument_number` counts as the
    /// function does (the writer is #1), for the method too, whose
    /// parameter of that number then gives the name, if any.
    fn check_valid_name(
        &self,
        native_context: &dyn NativeContext,
        argument_number: usize,
        subject_text: &str,
        checked_name: &CString,
    ) -> Result<(), NativeError> {
        // SAFETY: a NUL-terminated string.
        let name_status = unsafe { libxml2_sys::xmlValidateName(checked_name.as_ptr().cast(), 0) };
        if name_status == 0 {
            return Ok(());
        }
        let name_index = if self.is_method_call {
            argument_number
        } else {
            argument_number - 1
        };
        let name_part = match self.parameter_name_items.get(name_index) {
            Some(parameter_name) => format!(" (${parameter_name})"),
            None => String::new(),
        };
        Err(NativeError::create_throw(
            "ValueError",
            format!(
                "{}(): Argument #{argument_number}{name_part} must be a valid {subject_text}, \"{}\" given",
                native_context.get_function_name(),
                String::from_utf8_lossy(checked_name.as_bytes())
            ),
        ))
    }

    /// Runs a libxml2 writer call on the object's writer (php-src's
    /// `XMLWRITER_FROM_OBJECT` first): its result.
    fn run_on_writer(
        &self,
        native_context: &mut dyn NativeContext,
        writer_operation: impl FnOnce(*mut xmlTextWriter) -> c_int,
    ) -> Result<c_int, NativeError> {
        let writer_pointer = self.find_writer_pointer()?;
        let operation_result =
            run_libxml_operation(native_context, || writer_operation(writer_pointer));
        if let Some(native_error) = take_callback_error(native_context) {
            return Err(native_error);
        }
        Ok(operation_result)
    }

    /// The object's writer, or php-src's "Invalid or uninitialized
    /// XMLWriter object".
    fn find_writer_pointer(&self) -> Result<*mut xmlTextWriter, NativeError> {
        read_writer_payload(&self.writer_object)
            .and_then(|native_payload| {
                downcast_writer_payload(&native_payload)
                    .writer_state
                    .borrow()
                    .as_ref()
                    .map(|writer_handle| writer_handle.writer_pointer)
            })
            .ok_or_else(|| {
                NativeError::create_throw("Error", "Invalid or uninitialized XMLWriter object")
            })
    }

    /// Checks the object has a writer, before the argument checks.
    fn check_writer(&self) -> Result<(), NativeError> {
        self.find_writer_pointer().map(|_| ())
    }
}

fn convert_status_to_bool(call_status: c_int) -> NativeResult {
    Ok(PhpValue::Bool(call_status != -1))
}

/// A pointer for an optional string: NULL for none.
fn get_optional_pointer(optional_text: &Option<CString>) -> *const xmlChar {
    optional_text
        .as_ref()
        .map_or(std::ptr::null(), |present_text| {
            present_text.as_ptr().cast()
        })
}

type OneTextOperation = unsafe extern "C" fn(*mut xmlTextWriter, *const xmlChar) -> c_int;
type EndOperation = unsafe extern "C" fn(*mut xmlTextWriter) -> c_int;

/// php-src's `php_xmlwriter_string_arg()`.
fn run_text_operation(
    native_context: &mut dyn NativeContext,
    parameter_name_items: &'static [&'static str],
    subject_text: Option<&str>,
    text_operation: OneTextOperation,
) -> NativeResult {
    let writer_call = WriterCall::begin_call(native_context, parameter_name_items);
    let argument_text = writer_call.read_text(native_context, 0);
    writer_call.check_writer()?;
    if let Some(subject_text) = subject_text {
        writer_call.check_valid_name(native_context, 2, subject_text, &argument_text)?;
    }
    let call_status = writer_call.run_on_writer(native_context, |writer_pointer| {
        // SAFETY: a live writer and a NUL-terminated string.
        unsafe { text_operation(writer_pointer, argument_text.as_ptr().cast()) }
    })?;
    convert_status_to_bool(call_status)
}

/// php-src's `php_xmlwriter_end()`.
fn run_end_operation(
    native_context: &mut dyn NativeContext,
    end_operation: EndOperation,
) -> NativeResult {
    let writer_call = WriterCall::begin_call(native_context, &["writer"]);
    let call_status = writer_call.run_on_writer(native_context, |writer_pointer| {
        // SAFETY: a live writer.
        unsafe { end_operation(writer_pointer) }
    })?;
    convert_status_to_bool(call_status)
}

fn run_set_indent(native_context: &mut dyn NativeContext) -> NativeResult {
    let writer_call = WriterCall::begin_call(native_context, &["writer", "enable"]);
    let is_enabled = writer_call.read_bool(native_context, 0);
    let call_status = writer_call.run_on_writer(native_context, |writer_pointer| {
        // SAFETY: a live writer.
        unsafe { libxml2_sys::xmlTextWriterSetIndent(writer_pointer, c_int::from(is_enabled)) }
    })?;
    Ok(PhpValue::Bool(call_status == 0))
}

fn run_set_indent_string(native_context: &mut dyn NativeContext) -> NativeResult {
    run_text_operation(
        native_context,
        &["writer", "indentation"],
        None,
        libxml2_sys::xmlTextWriterSetIndentString,
    )
}

fn run_start_attribute(native_context: &mut dyn NativeContext) -> NativeResult {
    run_text_operation(
        native_context,
        &["writer", "name"],
        Some("attribute name"),
        libxml2_sys::xmlTextWriterStartAttribute,
    )
}

fn run_end_attribute(native_context: &mut dyn NativeContext) -> NativeResult {
    run_end_operation(native_context, libxml2_sys::xmlTextWriterEndAttribute)
}

fn run_start_attribute_ns(native_context: &mut dyn NativeContext) -> NativeResult {
    let writer_call =
        WriterCall::begin_call(native_context, &["writer", "prefix", "name", "namespace"]);
    let prefix_text = writer_call.read_nullable_text(native_context, 0);
    let name_text = writer_call.read_text(native_context, 1);
    let namespace_text = writer_call.read_nullable_text(native_context, 2);
    writer_call.check_writer()?;
    writer_call.check_valid_name(native_context, 3, "attribute name", &name_text)?;
    let call_status = writer_call.run_on_writer(native_context, |writer_pointer| {
        // SAFETY: a live writer and NUL-terminated strings or NULL.
        unsafe {
            libxml2_sys::xmlTextWriterStartAttributeNS(
                writer_pointer,
                get_optional_pointer(&prefix_text),
                name_text.as_ptr().cast(),
                get_optional_pointer(&namespace_text),
            )
        }
    })?;
    convert_status_to_bool(call_status)
}

fn run_write_attribute(native_context: &mut dyn NativeContext) -> NativeResult {
    let writer_call = WriterCall::begin_call(native_context, &["writer", "name", "value"]);
    let name_text = writer_call.read_text(native_context, 0);
    let value_text = writer_call.read_text(native_context, 1);
    writer_call.check_writer()?;
    writer_call.check_valid_name(native_context, 2, "attribute name", &name_text)?;
    let call_status = writer_call.run_on_writer(native_context, |writer_pointer| {
        // SAFETY: a live writer and NUL-terminated strings.
        unsafe {
            libxml2_sys::xmlTextWriterWriteAttribute(
                writer_pointer,
                name_text.as_ptr().cast(),
                value_text.as_ptr().cast(),
            )
        }
    })?;
    convert_status_to_bool(call_status)
}

fn run_write_attribute_ns(native_context: &mut dyn NativeContext) -> NativeResult {
    let writer_call = WriterCall::begin_call(
        native_context,
        &["writer", "prefix", "name", "namespace", "value"],
    );
    let prefix_text = writer_call.read_nullable_text(native_context, 0);
    let name_text = writer_call.read_text(native_context, 1);
    let namespace_text = writer_call.read_nullable_text(native_context, 2);
    let value_text = writer_call.read_text(native_context, 3);
    writer_call.check_writer()?;
    writer_call.check_valid_name(native_context, 3, "attribute name", &name_text)?;
    let call_status = writer_call.run_on_writer(native_context, |writer_pointer| {
        // SAFETY: a live writer and NUL-terminated strings or NULL.
        unsafe {
            libxml2_sys::xmlTextWriterWriteAttributeNS(
                writer_pointer,
                get_optional_pointer(&prefix_text),
                name_text.as_ptr().cast(),
                get_optional_pointer(&namespace_text),
                value_text.as_ptr().cast(),
            )
        }
    })?;
    convert_status_to_bool(call_status)
}

fn run_start_element(native_context: &mut dyn NativeContext) -> NativeResult {
    run_text_operation(
        native_context,
        &["writer", "name"],
        Some("element name"),
        libxml2_sys::xmlTextWriterStartElement,
    )
}

fn run_start_element_ns(native_context: &mut dyn NativeContext) -> NativeResult {
    let writer_call =
        WriterCall::begin_call(native_context, &["writer", "prefix", "name", "namespace"]);
    let prefix_text = writer_call.read_nullable_text(native_context, 0);
    let name_text = writer_call.read_text(native_context, 1);
    let namespace_text = writer_call.read_nullable_text(native_context, 2);
    writer_call.check_writer()?;
    writer_call.check_valid_name(native_context, 3, "element name", &name_text)?;
    let call_status = writer_call.run_on_writer(native_context, |writer_pointer| {
        // SAFETY: a live writer and NUL-terminated strings or NULL.
        unsafe {
            libxml2_sys::xmlTextWriterStartElementNS(
                writer_pointer,
                get_optional_pointer(&prefix_text),
                name_text.as_ptr().cast(),
                get_optional_pointer(&namespace_text),
            )
        }
    })?;
    convert_status_to_bool(call_status)
}

fn run_end_element(native_context: &mut dyn NativeContext) -> NativeResult {
    run_end_operation(native_context, libxml2_sys::xmlTextWriterEndElement)
}

fn run_full_end_element(native_context: &mut dyn NativeContext) -> NativeResult {
    run_end_operation(native_context, libxml2_sys::xmlTextWriterFullEndElement)
}

fn run_write_element(native_context: &mut dyn NativeContext) -> NativeResult {
    let writer_call = WriterCall::begin_call(native_context, &["writer", "name", "content"]);
    let name_text = writer_call.read_text(native_context, 0);
    let content_text = writer_call.read_nullable_text(native_context, 1);
    writer_call.check_writer()?;
    writer_call.check_valid_name(native_context, 2, "element name", &name_text)?;
    let call_status = writer_call.run_on_writer(native_context, |writer_pointer| {
        // SAFETY: a live writer and NUL-terminated strings.
        unsafe {
            match &content_text {
                None => {
                    if libxml2_sys::xmlTextWriterStartElement(
                        writer_pointer,
                        name_text.as_ptr().cast(),
                    ) == -1
                    {
                        return -1;
                    }
                    libxml2_sys::xmlTextWriterEndElement(writer_pointer)
                }
                Some(content_text) => libxml2_sys::xmlTextWriterWriteElement(
                    writer_pointer,
                    name_text.as_ptr().cast(),
                    content_text.as_ptr().cast(),
                ),
            }
        }
    })?;
    convert_status_to_bool(call_status)
}

fn run_write_element_ns(native_context: &mut dyn NativeContext) -> NativeResult {
    let writer_call = WriterCall::begin_call(
        native_context,
        &["writer", "prefix", "name", "namespace", "content"],
    );
    let prefix_text = writer_call.read_nullable_text(native_context, 0);
    let name_text = writer_call.read_text(native_context, 1);
    let namespace_text = writer_call.read_nullable_text(native_context, 2);
    let content_text = writer_call.read_nullable_text(native_context, 3);
    writer_call.check_writer()?;
    writer_call.check_valid_name(native_context, 3, "element name", &name_text)?;
    let call_status = writer_call.run_on_writer(native_context, |writer_pointer| {
        // SAFETY: a live writer and NUL-terminated strings or NULL.
        unsafe {
            match &content_text {
                None => {
                    if libxml2_sys::xmlTextWriterStartElementNS(
                        writer_pointer,
                        get_optional_pointer(&prefix_text),
                        name_text.as_ptr().cast(),
                        get_optional_pointer(&namespace_text),
                    ) == -1
                    {
                        return -1;
                    }
                    libxml2_sys::xmlTextWriterEndElement(writer_pointer)
                }
                Some(content_text) => libxml2_sys::xmlTextWriterWriteElementNS(
                    writer_pointer,
                    get_optional_pointer(&prefix_text),
                    name_text.as_ptr().cast(),
                    get_optional_pointer(&namespace_text),
                    content_text.as_ptr().cast(),
                ),
            }
        }
    })?;
    convert_status_to_bool(call_status)
}

fn run_start_pi(native_context: &mut dyn NativeContext) -> NativeResult {
    run_text_operation(
        native_context,
        &["writer", "target"],
        Some("PI target"),
        libxml2_sys::xmlTextWriterStartPI,
    )
}

fn run_end_pi(native_context: &mut dyn NativeContext) -> NativeResult {
    run_end_operation(native_context, libxml2_sys::xmlTextWriterEndPI)
}

/// The functions that take a name (checked as `subject_text`) and a
/// content string: `writePi()`, `writeDtdElement()`, `writeDtdAttlist()`.
fn run_name_content_operation(
    native_context: &mut dyn NativeContext,
    parameter_name_items: &'static [&'static str],
    subject_text: &str,
    name_content_operation: unsafe extern "C" fn(
        *mut xmlTextWriter,
        *const xmlChar,
        *const xmlChar,
    ) -> c_int,
) -> NativeResult {
    let writer_call = WriterCall::begin_call(native_context, parameter_name_items);
    let name_text = writer_call.read_text(native_context, 0);
    let content_text = writer_call.read_text(native_context, 1);
    writer_call.check_writer()?;
    writer_call.check_valid_name(native_context, 2, subject_text, &name_text)?;
    let call_status = writer_call.run_on_writer(native_context, |writer_pointer| {
        // SAFETY: a live writer and NUL-terminated strings.
        unsafe {
            name_content_operation(
                writer_pointer,
                name_text.as_ptr().cast(),
                content_text.as_ptr().cast(),
            )
        }
    })?;
    convert_status_to_bool(call_status)
}

fn run_write_pi(native_context: &mut dyn NativeContext) -> NativeResult {
    run_name_content_operation(
        native_context,
        &["writer", "target", "content"],
        "PI target",
        libxml2_sys::xmlTextWriterWritePI,
    )
}

fn run_start_cdata(native_context: &mut dyn NativeContext) -> NativeResult {
    run_end_operation(native_context, libxml2_sys::xmlTextWriterStartCDATA)
}

fn run_end_cdata(native_context: &mut dyn NativeContext) -> NativeResult {
    run_end_operation(native_context, libxml2_sys::xmlTextWriterEndCDATA)
}

fn run_write_cdata(native_context: &mut dyn NativeContext) -> NativeResult {
    run_text_operation(
        native_context,
        &["writer", "content"],
        None,
        libxml2_sys::xmlTextWriterWriteCDATA,
    )
}

fn run_write_raw(native_context: &mut dyn NativeContext) -> NativeResult {
    run_text_operation(
        native_context,
        &["writer", "content"],
        None,
        libxml2_sys::xmlTextWriterWriteRaw,
    )
}

fn run_write_text(native_context: &mut dyn NativeContext) -> NativeResult {
    run_text_operation(
        native_context,
        &["writer", "content"],
        None,
        libxml2_sys::xmlTextWriterWriteString,
    )
}

fn run_start_comment(native_context: &mut dyn NativeContext) -> NativeResult {
    run_end_operation(native_context, libxml2_sys::xmlTextWriterStartComment)
}

fn run_end_comment(native_context: &mut dyn NativeContext) -> NativeResult {
    run_end_operation(native_context, libxml2_sys::xmlTextWriterEndComment)
}

fn run_write_comment(native_context: &mut dyn NativeContext) -> NativeResult {
    run_text_operation(
        native_context,
        &["writer", "content"],
        None,
        libxml2_sys::xmlTextWriterWriteComment,
    )
}

fn run_start_document(native_context: &mut dyn NativeContext) -> NativeResult {
    let writer_call = WriterCall::begin_call(
        native_context,
        &["writer", "version", "encoding", "standalone"],
    );
    let version_text = writer_call.read_nullable_text(native_context, 0);
    // The encoding is a path argument (`p!`): no NUL bytes.
    if let Some(encoding_text) =
        native_context.read_optional_string_argument(1 + writer_call.argument_offset)
        && encoding_text.get_byte_slice().contains(&0)
    {
        return Err(native_context.create_argument_error(
            "ValueError",
            2 + writer_call.argument_offset,
            "encoding",
            "must not contain any null bytes",
        ));
    }
    let encoding_text = writer_call.read_nullable_text(native_context, 1);
    let standalone_text = writer_call.read_nullable_text(native_context, 2);
    let call_status = writer_call.run_on_writer(native_context, |writer_pointer| {
        // SAFETY: a live writer and NUL-terminated strings or NULL.
        unsafe {
            libxml2_sys::xmlTextWriterStartDocument(
                writer_pointer,
                get_optional_pointer(&version_text).cast(),
                get_optional_pointer(&encoding_text).cast(),
                get_optional_pointer(&standalone_text).cast(),
            )
        }
    })?;
    convert_status_to_bool(call_status)
}

fn run_end_document(native_context: &mut dyn NativeContext) -> NativeResult {
    run_end_operation(native_context, libxml2_sys::xmlTextWriterEndDocument)
}

fn run_start_dtd(native_context: &mut dyn NativeContext) -> NativeResult {
    let writer_call = WriterCall::begin_call(
        native_context,
        &["writer", "qualifiedName", "publicId", "systemId"],
    );
    let name_text = writer_call.read_text(native_context, 0);
    let public_text = writer_call.read_nullable_text(native_context, 1);
    let system_text = writer_call.read_nullable_text(native_context, 2);
    let call_status = writer_call.run_on_writer(native_context, |writer_pointer| {
        // SAFETY: a live writer and NUL-terminated strings or NULL.
        unsafe {
            libxml2_sys::xmlTextWriterStartDTD(
                writer_pointer,
                name_text.as_ptr().cast(),
                get_optional_pointer(&public_text),
                get_optional_pointer(&system_text),
            )
        }
    })?;
    convert_status_to_bool(call_status)
}

fn run_end_dtd(native_context: &mut dyn NativeContext) -> NativeResult {
    run_end_operation(native_context, libxml2_sys::xmlTextWriterEndDTD)
}

fn run_write_dtd(native_context: &mut dyn NativeContext) -> NativeResult {
    let writer_call = WriterCall::begin_call(
        native_context,
        &["writer", "name", "publicId", "systemId", "content"],
    );
    let name_text = writer_call.read_text(native_context, 0);
    let public_text = writer_call.read_nullable_text(native_context, 1);
    let system_text = writer_call.read_nullable_text(native_context, 2);
    let subset_text = writer_call.read_nullable_text(native_context, 3);
    let call_status = writer_call.run_on_writer(native_context, |writer_pointer| {
        // SAFETY: a live writer and NUL-terminated strings or NULL.
        unsafe {
            libxml2_sys::xmlTextWriterWriteDTD(
                writer_pointer,
                name_text.as_ptr().cast(),
                get_optional_pointer(&public_text),
                get_optional_pointer(&system_text),
                get_optional_pointer(&subset_text),
            )
        }
    })?;
    convert_status_to_bool(call_status)
}

fn run_start_dtd_element(native_context: &mut dyn NativeContext) -> NativeResult {
    run_text_operation(
        native_context,
        &["writer", "qualifiedName"],
        Some("element name"),
        libxml2_sys::xmlTextWriterStartDTDElement,
    )
}

fn run_end_dtd_element(native_context: &mut dyn NativeContext) -> NativeResult {
    run_end_operation(native_context, libxml2_sys::xmlTextWriterEndDTDElement)
}

fn run_write_dtd_element(native_context: &mut dyn NativeContext) -> NativeResult {
    run_name_content_operation(
        native_context,
        &["writer", "name", "content"],
        "element name",
        libxml2_sys::xmlTextWriterWriteDTDElement,
    )
}

fn run_start_dtd_attlist(native_context: &mut dyn NativeContext) -> NativeResult {
    run_text_operation(
        native_context,
        &["writer", "name"],
        Some("element name"),
        libxml2_sys::xmlTextWriterStartDTDAttlist,
    )
}

fn run_end_dtd_attlist(native_context: &mut dyn NativeContext) -> NativeResult {
    run_end_operation(native_context, libxml2_sys::xmlTextWriterEndDTDAttlist)
}

fn run_write_dtd_attlist(native_context: &mut dyn NativeContext) -> NativeResult {
    run_name_content_operation(
        native_context,
        &["writer", "name", "content"],
        "element name",
        libxml2_sys::xmlTextWriterWriteDTDAttlist,
    )
}

fn run_start_dtd_entity(native_context: &mut dyn NativeContext) -> NativeResult {
    let writer_call = WriterCall::begin_call(native_context, &["writer", "name", "isParam"]);
    let name_text = writer_call.read_text(native_context, 0);
    let is_parameter = writer_call.read_bool(native_context, 1);
    writer_call.check_writer()?;
    writer_call.check_valid_name(native_context, 2, "attribute name", &name_text)?;
    let call_status = writer_call.run_on_writer(native_context, |writer_pointer| {
        // SAFETY: a live writer and a NUL-terminated string.
        unsafe {
            libxml2_sys::xmlTextWriterStartDTDEntity(
                writer_pointer,
                c_int::from(is_parameter),
                name_text.as_ptr().cast(),
            )
        }
    })?;
    convert_status_to_bool(call_status)
}

fn run_end_dtd_entity(native_context: &mut dyn NativeContext) -> NativeResult {
    run_end_operation(native_context, libxml2_sys::xmlTextWriterEndDTDEntity)
}

fn run_write_dtd_entity(native_context: &mut dyn NativeContext) -> NativeResult {
    let writer_call = WriterCall::begin_call(
        native_context,
        &[
            "writer",
            "name",
            "content",
            "isParam",
            "publicId",
            "systemId",
            "notationData",
        ],
    );
    let name_text = writer_call.read_text(native_context, 0);
    let content_text = writer_call.read_text(native_context, 1);
    let is_parameter = writer_call.read_bool(native_context, 2);
    let public_text = writer_call.read_nullable_text(native_context, 3);
    let system_text = writer_call.read_nullable_text(native_context, 4);
    let notation_text = writer_call.read_nullable_text(native_context, 5);
    writer_call.check_writer()?;
    writer_call.check_valid_name(native_context, 2, "element name", &name_text)?;
    let call_status = writer_call.run_on_writer(native_context, |writer_pointer| {
        // SAFETY: a live writer and NUL-terminated strings or NULL.
        unsafe {
            libxml2_sys::xmlTextWriterWriteDTDEntity(
                writer_pointer,
                c_int::from(is_parameter),
                name_text.as_ptr().cast(),
                get_optional_pointer(&public_text),
                get_optional_pointer(&system_text),
                get_optional_pointer(&notation_text),
                content_text.as_ptr().cast(),
            )
        }
    })?;
    convert_status_to_bool(call_status)
}

// ---- opening writers ----

/// The folder part of a path (`zend_dirname()`).
fn find_folder_path(path_bytes: &[u8]) -> Vec<u8> {
    let mut path_end = path_bytes.len();
    while path_end > 0 && path_bytes[path_end - 1] == b'/' {
        path_end -= 1;
    }
    if path_end == 0 {
        return b"/".to_vec();
    }
    while path_end > 0 && path_bytes[path_end - 1] != b'/' {
        path_end -= 1;
    }
    if path_end == 0 {
        return b".".to_vec();
    }
    while path_end > 0 && path_bytes[path_end - 1] == b'/' {
        path_end -= 1;
    }
    if path_end == 0 {
        return b"/".to_vec();
    }
    path_bytes[..path_end].to_vec()
}

/// php-src's `expand_filepath()`: an absolute path with `.` and `..`
/// resolved by name, from the current folder.
fn expand_file_path(source_path: &[u8]) -> Option<Vec<u8>> {
    let mut full_path = Vec::new();
    if !source_path.starts_with(b"/") {
        let current_dir = std::env::current_dir().ok()?;
        full_path.extend_from_slice(&php_stream::convert_path_to_bytes(&current_dir));
        full_path.push(b'/');
    }
    full_path.extend_from_slice(source_path);
    let mut part_items: Vec<&[u8]> = Vec::new();
    for path_part in full_path.split(|path_byte| *path_byte == b'/') {
        match path_part {
            b"" | b"." => {}
            b".." => {
                part_items.pop();
            }
            _ => part_items.push(path_part),
        }
    }
    let mut expanded_path = Vec::new();
    for path_part in part_items {
        expanded_path.push(b'/');
        expanded_path.extend_from_slice(path_part);
    }
    if expanded_path.is_empty() {
        expanded_path.push(b'/');
    }
    (expanded_path.len() < PATH_LENGTH_LIMIT).then_some(expanded_path)
}

/// php-src's `_xmlwriter_get_valid_file_path()`: the path to open, or
/// `None` when it can't be resolved.
fn resolve_writer_path(
    native_context: &mut dyn NativeContext,
    source_bytes: &[u8],
) -> Option<Vec<u8>> {
    let source_text = make_c_string(source_bytes);
    // SAFETY: plain libxml2 URI calls on NUL-terminated strings.
    let has_scheme = unsafe {
        let parsed_uri = libxml2_sys::xmlCreateURI();
        if parsed_uri.is_null() {
            return None;
        }
        let escaped_source =
            libxml2_sys::xmlURIEscapeStr(source_text.as_ptr().cast(), c":".as_ptr().cast());
        libxml2_sys::xmlParseURIReference(parsed_uri, escaped_source.cast());
        libxml2_sys::nphp_xml_free(escaped_source.cast());
        let has_scheme = !(*parsed_uri).scheme.is_null();
        libxml2_sys::xmlFreeURI(parsed_uri);
        has_scheme
    };
    let source_bytes = source_text.as_bytes();
    let mut local_path = source_bytes;
    let mut is_file_uri = false;
    if has_scheme {
        if source_bytes.len() >= 8 && source_bytes[..8].eq_ignore_ascii_case(b"file:///") {
            if source_bytes.len() == 8 {
                return None;
            }
            is_file_uri = true;
            local_path = &source_bytes[7..];
        } else if source_bytes.len() >= 17
            && source_bytes[..17].eq_ignore_ascii_case(b"file://localhost/")
        {
            if source_bytes.len() == 17 {
                return None;
            }
            is_file_uri = true;
            local_path = &source_bytes[16..];
        }
    }
    if has_scheme && !is_file_uri {
        return Some(source_bytes.to_vec());
    }
    let file_access = native_context.get_file_access();
    let resolved_path = match file_access.canonicalize_path(&php_stream::make_os_path(local_path)) {
        Ok(canonical_path) => php_stream::convert_path_to_bytes(&canonical_path),
        Err(_) => expand_file_path(local_path)?,
    };
    if !local_path.is_empty()
        && !file_access.is_path_present(&php_stream::make_os_path(&find_folder_path(local_path)))
    {
        return None;
    }
    Some(resolved_path)
}

/// The `uri` argument (php-src's `p`): a `ValueError` for NUL bytes or an
/// empty path.
fn read_uri_argument(native_context: &dyn NativeContext) -> Result<PhpString, NativeError> {
    let uri_text = native_context.read_string_argument(0);
    if uri_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "uri",
            "must not contain any null bytes",
        ));
    }
    if uri_text.get_byte_slice().is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "uri",
            "must not be empty",
        ));
    }
    Ok(uri_text)
}

/// A writer to `resolved_path`, opened through the libxml extension's
/// stream access.
fn open_uri_writer(
    native_context: &mut dyn NativeContext,
    resolved_path: &[u8],
) -> Result<Option<WriterHandle>, NativeError> {
    let path_text = make_c_string(resolved_path);
    let writer_pointer = run_libxml_operation(native_context, || {
        // SAFETY: plain libxml2 call on a NUL-terminated string.
        unsafe { libxml2_sys::xmlNewTextWriterFilename(path_text.as_ptr(), 0) }
    });
    let writer_handle = (!writer_pointer.is_null()).then_some(WriterHandle {
        writer_pointer,
        memory_output: None,
    });
    if let Some(native_error) = take_callback_error(native_context) {
        return Err(native_error);
    }
    Ok(writer_handle)
}

/// `xmlwriter_open_uri()` and `XMLWriter::openUri()`.
fn run_open_uri(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = native_context.get_this_object();
    let uri_text = read_uri_argument(native_context)?;
    let Some(resolved_path) = resolve_writer_path(native_context, uri_text.get_byte_slice()) else {
        native_context.report_warning("Unable to resolve file path");
        return Ok(PhpValue::Bool(false));
    };
    let Some(writer_handle) = open_uri_writer(native_context, &resolved_path)? else {
        return Ok(PhpValue::Bool(false));
    };
    attach_opened_writer(native_context, this_object, writer_handle)
}

/// Gives the writer to `$this` (true), or to a new `XMLWriter` the
/// function returns.
fn attach_opened_writer(
    native_context: &mut dyn NativeContext,
    this_object: Option<ObjectHandle>,
    writer_handle: WriterHandle,
) -> NativeResult {
    match this_object {
        Some(this_object) => {
            store_writer_handle(native_context, &this_object, writer_handle);
            Ok(PhpValue::Bool(true))
        }
        None => {
            let writer_object = match native_context.create_bare_object(WRITER_CLASS) {
                Ok(writer_object) => writer_object,
                Err(native_error) => {
                    run_libxml_operation(native_context, || drop(writer_handle));
                    return Err(native_error);
                }
            };
            store_writer_handle(native_context, &writer_object, writer_handle);
            Ok(PhpValue::Object(writer_object))
        }
    }
}

unsafe extern "C" fn write_memory_bytes(
    output_pointer: *mut c_void,
    written_buffer: *const c_char,
    buffer_length: c_int,
) -> c_int {
    // SAFETY: the context is the output `Vec` this module made, and
    // libxml2 gives `buffer_length` readable bytes.
    unsafe {
        let output_buffer = &mut *output_pointer.cast::<Vec<u8>>();
        output_buffer.extend_from_slice(std::slice::from_raw_parts(
            written_buffer.cast::<u8>(),
            buffer_length.max(0) as usize,
        ));
    }
    buffer_length
}

unsafe extern "C" fn close_memory_output(output_pointer: *mut c_void) -> c_int {
    // SAFETY: the output `Vec` this module made, freed once.
    drop(unsafe { Box::from_raw(output_pointer.cast::<Vec<u8>>()) });
    0
}

/// php-src's `xml_writer_create_in_memory()`.
fn create_memory_writer() -> Option<WriterHandle> {
    let output_pointer = Box::into_raw(Box::new(Vec::<u8>::new()));
    // SAFETY: the output buffer owns the `Vec` from here on, and the
    // writer owns the output buffer.
    unsafe {
        let output_buffer = libxml2_sys::xmlOutputBufferCreateIO(
            Some(write_memory_bytes),
            Some(close_memory_output),
            output_pointer.cast(),
            std::ptr::null_mut(),
        );
        if output_buffer.is_null() {
            drop(Box::from_raw(output_pointer));
            return None;
        }
        let writer_pointer = libxml2_sys::xmlNewTextWriter(output_buffer);
        if writer_pointer.is_null() {
            libxml2_sys::xmlOutputBufferClose(output_buffer);
            return None;
        }
        Some(WriterHandle {
            writer_pointer,
            memory_output: Some(output_pointer),
        })
    }
}

/// `xmlwriter_open_memory()` and `XMLWriter::openMemory()`.
fn run_open_memory(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = native_context.get_this_object();
    let Some(writer_handle) = run_libxml_operation(native_context, create_memory_writer) else {
        return Ok(PhpValue::Bool(false));
    };
    attach_opened_writer(native_context, this_object, writer_handle)
}

/// php-src's `xml_writer_create_static()`: a new object of the called
/// class, made with its constructor, that gets the writer.
fn create_static_writer(
    native_context: &mut dyn NativeContext,
    writer_handle: WriterHandle,
) -> NativeResult {
    let class_name = native_context.get_called_class_name().map_or_else(
        || WRITER_CLASS.to_string(),
        |class_name| class_name.convert_to_lossy_text(),
    );
    match native_context.create_object(&class_name, Vec::new()) {
        Ok(writer_object) => {
            store_writer_handle(native_context, &writer_object, writer_handle);
            Ok(PhpValue::Object(writer_object))
        }
        Err(native_error) => {
            run_libxml_operation(native_context, || drop(writer_handle));
            Err(native_error)
        }
    }
}

fn create_writer_error() -> NativeError {
    NativeError::create_throw("Error", "Could not construct libxml writer")
}

/// `XMLWriter::toUri()`.
fn run_to_uri(native_context: &mut dyn NativeContext) -> NativeResult {
    let uri_text = read_uri_argument(native_context)?;
    let Some(resolved_path) = resolve_writer_path(native_context, uri_text.get_byte_slice()) else {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "uri",
            "must resolve to a valid file path",
        ));
    };
    let Some(writer_handle) = open_uri_writer(native_context, &resolved_path)? else {
        return Err(create_writer_error());
    };
    create_static_writer(native_context, writer_handle)
}

/// `XMLWriter::toMemory()`.
fn run_to_memory(native_context: &mut dyn NativeContext) -> NativeResult {
    let Some(writer_handle) = run_libxml_operation(native_context, create_memory_writer) else {
        return Err(create_writer_error());
    };
    create_static_writer(native_context, writer_handle)
}

unsafe extern "C" fn write_resource_bytes(
    resource_pointer: *mut c_void,
    written_buffer: *const c_char,
    buffer_length: c_int,
) -> c_int {
    // SAFETY: the context is the resource this module boxed, and libxml2
    // gives `buffer_length` readable bytes.
    let (resource_handle, written_bytes) = unsafe {
        (
            &*resource_pointer.cast::<ResourceHandle>(),
            std::slice::from_raw_parts(written_buffer.cast::<u8>(), buffer_length.max(0) as usize),
        )
    };
    // A stream closed meanwhile (`fclose()`) takes no more output.
    let Some(php_stream) = PhpStream::find_resource_stream(resource_handle) else {
        return -1;
    };
    with_active_context(|native_context| php_stream.write_bytes(native_context, written_bytes))
        .flatten()
        .map_or(-1, |written_count| written_count as c_int)
}

unsafe extern "C" fn release_resource_output(resource_pointer: *mut c_void) -> c_int {
    // The stream isn't closed: the writer only held a reference to it.
    // SAFETY: the resource this module boxed, freed once.
    drop(unsafe { Box::from_raw(resource_pointer.cast::<ResourceHandle>()) });
    0
}

/// `XMLWriter::toStream()`.
fn run_to_stream(native_context: &mut dyn NativeContext) -> NativeResult {
    let stream_value = native_context.read_argument(0).resolve_reference();
    let PhpValue::Resource(resource_handle) = stream_value else {
        return Err(php_stream::create_resource_type_error(
            native_context,
            0,
            "stream",
            &stream_value,
        ));
    };
    if PhpStream::find_resource_stream(&resource_handle).is_none() {
        return Err(NativeError::create_type_error(format!(
            "{}(): supplied resource is not a valid stream resource",
            native_context.get_function_name()
        )));
    }
    let resource_pointer = Box::into_raw(Box::new(resource_handle)).cast::<c_void>();
    let writer_handle = run_libxml_operation(native_context, || {
        // SAFETY: the output buffer owns the boxed resource from here on,
        // and the writer owns the output buffer.
        unsafe {
            let output_buffer = libxml2_sys::xmlOutputBufferCreateIO(
                Some(write_resource_bytes),
                Some(release_resource_output),
                resource_pointer,
                std::ptr::null_mut(),
            );
            if output_buffer.is_null() {
                release_resource_output(resource_pointer);
                return Err("Could not construct libxml output buffer");
            }
            let writer_pointer = libxml2_sys::xmlNewTextWriter(output_buffer);
            if writer_pointer.is_null() {
                libxml2_sys::xmlOutputBufferClose(output_buffer);
                return Err("Could not construct libxml writer");
            }
            Ok(WriterHandle {
                writer_pointer,
                memory_output: None,
            })
        }
    })
    .map_err(|error_message| NativeError::create_throw("Error", error_message))?;
    create_static_writer(native_context, writer_handle)
}

// ---- output ----

/// php-src's `php_xmlwriter_flush()`.
fn flush_writer_output(
    native_context: &mut dyn NativeContext,
    is_string_forced: bool,
) -> NativeResult {
    let writer_call = WriterCall::begin_call(native_context, &["writer", "flush"]);
    let should_empty = writer_call.read_bool(native_context, 0);
    writer_call.check_writer()?;
    let memory_output =
        read_writer_payload(&writer_call.writer_object).and_then(|native_payload| {
            downcast_writer_payload(&native_payload)
                .writer_state
                .borrow()
                .as_ref()
                .and_then(|writer_handle| writer_handle.memory_output)
        });
    if is_string_forced && memory_output.is_none() {
        return Ok(make_string_value(b""));
    }
    let output_count = writer_call.run_on_writer(native_context, |writer_pointer| {
        // SAFETY: a live writer.
        unsafe { libxml2_sys::xmlTextWriterFlush(writer_pointer) }
    })?;
    match memory_output {
        // SAFETY: the output lives as long as the writer, which the
        // object still holds.
        Some(output_pointer) => unsafe {
            let output_buffer = &mut *output_pointer;
            if should_empty {
                Ok(make_string_value(&std::mem::take(output_buffer)))
            } else {
                Ok(make_string_value(output_buffer))
            }
        },
        None => Ok(PhpValue::Int(i64::from(output_count))),
    }
}

fn run_output_memory(native_context: &mut dyn NativeContext) -> NativeResult {
    flush_writer_output(native_context, true)
}

fn run_flush_writer(native_context: &mut dyn NativeContext) -> NativeResult {
    flush_writer_output(native_context, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_folders_as_zend_dirname_does() {
        assert_eq!(find_folder_path(b"foo/bar.tmp"), b"foo");
        assert_eq!(find_folder_path(b"bar.tmp"), b".");
        assert_eq!(find_folder_path(b"/bar.tmp"), b"/");
    }

    #[test]
    fn expands_relative_parts() {
        assert_eq!(
            expand_file_path(b"/a/./b/../c").as_deref(),
            Some(&b"/a/c"[..])
        );
    }
}
