//! `CurlHandle` and the easy interface, ported from php-src's
//! `interface.c`: a `CurlHandle` object holds a libcurl easy handle and
//! what PHP gave it (callables, streams, the post fields, ...), which
//! libcurl's callbacks read while a transfer runs.
//!
//! The callbacks get the handle's [`EasyPayload`] (it lives in an `Rc` that
//! doesn't move, so libcurl keeps its address) and the engine from the
//! curl function that is running (`callback_context`). They never hold a
//! borrow of the payload's state while PHP code runs, so that code may
//! call `curl_setopt()` and the other functions on the same handle; the
//! ones php-src refuses there (`curl_reset()`, `curl_close()`) throw.

use std::cell::{Cell, RefCell, UnsafeCell};
use std::ffi::{c_char, c_double, c_int, c_long, c_void};
use std::rc::Rc;

use nphp_curl_sys as curl_sys;
use nphp_curl_sys::CURL;
use nphp_ext_api::nphp_runtime::php_object::{find_live_object, get_object_id_limit};
use nphp_ext_api::php_stream::PhpStream;
use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, ObjectHandle, ObjectPayload,
    PhpArray, PhpValue, ResourceHandle, make_string_value,
};

use crate::callback_context::{run_in_context, run_with_context};
use crate::curl_constant::*;
use crate::post_field::{FilePartSource, build_mime_post, make_c_string};
use crate::share_handle::SharePayload;
use crate::{create_error, describe_callable_problem, read_c_bytes, stdio_cookie};

/// Where the response body (or the headers) go: php-src's
/// `PHP_CURL_STDOUT`, `PHP_CURL_FILE`, `PHP_CURL_USER`, `PHP_CURL_RETURN`
/// and `PHP_CURL_IGNORE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriteMethod {
    StandardOutput,
    FileStream,
    UserCallback,
    ReturnBuffer,
    IgnoreData,
}

/// Where a request body comes from: `PHP_CURL_DIRECT` or `PHP_CURL_USER`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadMethod {
    DirectStream,
    UserCallback,
}

/// php-src's `php_curl_write`.
pub(crate) struct WriteHandler {
    pub(crate) write_method: WriteMethod,
    pub(crate) callable_value: Option<PhpValue>,
    pub(crate) stream_resource: Option<ResourceHandle>,
    pub(crate) buffer_bytes: Vec<u8>,
}

/// php-src's `php_curl_read`.
pub(crate) struct ReadHandler {
    pub(crate) read_method: ReadMethod,
    pub(crate) callable_value: Option<PhpValue>,
    pub(crate) stream_resource: Option<ResourceHandle>,
}

/// What libcurl may still use after `curl_setopt()` returned, freed with
/// the last handle that shares it (php-src's `_php_curl_free`, shared by a
/// handle and its copies).
#[derive(Default)]
pub(crate) struct CurlFreeList {
    /// The `curl_slist`s of list options, by option while the handle has
    /// no copies.
    slist_items: Vec<(Option<i64>, *mut curl_sys::curl_slist)>,
    mime_items: Vec<*mut curl_sys::curl_mime>,
    /// Boxed: libcurl keeps each source's address, which must not move
    /// when the list grows.
    #[allow(clippy::vec_box)]
    file_source_items: Vec<Box<FilePartSource>>,
}

impl Drop for CurlFreeList {
    fn drop(&mut self) {
        // SAFETY: every easy handle that used these has been cleaned up;
        // the MIME structures go first, as their parts call back into the
        // file sources.
        unsafe {
            for mime_pointer in self.mime_items.drain(..) {
                curl_sys::curl_mime_free(mime_pointer);
            }
            for (_, slist_pointer) in self.slist_items.drain(..) {
                curl_sys::curl_slist_free_all(slist_pointer);
            }
        }
        self.file_source_items.clear();
    }
}

/// The PHP side of a handle (php-src's `php_curl` without `cp`).
pub(crate) struct EasyState {
    pub(crate) write_handler: WriteHandler,
    pub(crate) header_handler: WriteHandler,
    pub(crate) read_handler: ReadHandler,
    pub(crate) stderr_resource: Option<ResourceHandle>,
    pub(crate) stderr_file: *mut libc::FILE,
    pub(crate) progress_callable: Option<PhpValue>,
    pub(crate) xferinfo_callable: Option<PhpValue>,
    pub(crate) fnmatch_callable: Option<PhpValue>,
    pub(crate) debug_callable: Option<PhpValue>,
    pub(crate) prereq_callable: Option<PhpValue>,
    pub(crate) hostkey_callable: Option<PhpValue>,
    /// The request headers libcurl sent (`CURLINFO_HEADER_OUT`).
    pub(crate) header_out: Option<Vec<u8>>,
    pub(crate) error_number: c_int,
    pub(crate) post_fields: Option<PhpValue>,
    pub(crate) private_data: Option<PhpValue>,
    pub(crate) share_object: Option<ObjectHandle>,
    pub(crate) free_list: Rc<RefCell<CurlFreeList>>,
}

/// A `CurlHandle` object's data.
pub(crate) struct EasyPayload {
    curl_easy: Cell<*mut CURL>,
    pub(crate) easy_state: RefCell<EasyState>,
    /// The object's id, found the first time a callback needs the object
    /// (0 until then for a `clone`).
    object_id: Cell<u32>,
    in_callback: Cell<bool>,
    /// Set while the handle is freed, so callbacks libcurl makes then do
    /// nothing.
    is_closing: Cell<bool>,
    /// The post fields a `clone` still has to build its own MIME parts
    /// from (its own file streams), as php-src's `curl_clone_obj()` does.
    pending_post: RefCell<Option<PhpArray>>,
    /// How many `curl_exec()` (and other libcurl calls that transfer) of
    /// the handle are running.
    transfer_depth: Cell<u32>,
    /// How many multi handles the handle is added to.
    multi_count: Cell<u32>,
    /// `CURLOPT_ERRORBUFFER`.
    error_buffer: Box<UnsafeCell<[u8; curl_sys::CURL_ERROR_SIZE + 1]>>,
}

/// Ends a transfer started with [`EasyPayload::enter_transfer`].
pub(crate) struct TransferGuard<'payload> {
    easy_payload: &'payload EasyPayload,
}

impl Drop for TransferGuard<'_> {
    fn drop(&mut self) {
        let transfer_depth = &self.easy_payload.transfer_depth;
        transfer_depth.set(transfer_depth.get().saturating_sub(1));
    }
}

/// How a call of a PHP callback ended.
enum CallbackOutcome {
    Returned(PhpValue),
    /// The callback threw (the exception waits for the curl function to
    /// return); `is_fatal` for `exit()` and fatal errors, which stop the
    /// transfer.
    Failed {
        is_fatal: bool,
    },
    /// No curl function is running, so PHP can't be called.
    NotCalled,
}

impl EasyState {
    fn create_initial(free_list: Rc<RefCell<CurlFreeList>>) -> Self {
        EasyState {
            write_handler: WriteHandler {
                write_method: WriteMethod::StandardOutput,
                callable_value: None,
                stream_resource: None,
                buffer_bytes: Vec::new(),
            },
            header_handler: WriteHandler {
                write_method: WriteMethod::IgnoreData,
                callable_value: None,
                stream_resource: None,
                buffer_bytes: Vec::new(),
            },
            read_handler: ReadHandler {
                read_method: ReadMethod::DirectStream,
                callable_value: None,
                stream_resource: None,
            },
            stderr_resource: None,
            stderr_file: std::ptr::null_mut(),
            progress_callable: None,
            xferinfo_callable: None,
            fnmatch_callable: None,
            debug_callable: None,
            prereq_callable: None,
            hostkey_callable: None,
            header_out: None,
            error_number: 0,
            post_fields: None,
            private_data: None,
            share_object: None,
            free_list,
        }
    }
}

impl EasyPayload {
    fn create_payload(curl_easy: *mut CURL, free_list: Rc<RefCell<CurlFreeList>>) -> Self {
        EasyPayload {
            curl_easy: Cell::new(curl_easy),
            easy_state: RefCell::new(EasyState::create_initial(free_list)),
            object_id: Cell::new(0),
            in_callback: Cell::new(false),
            is_closing: Cell::new(false),
            pending_post: RefCell::new(None),
            transfer_depth: Cell::new(0),
            multi_count: Cell::new(0),
            error_buffer: Box::new(UnsafeCell::new([0; curl_sys::CURL_ERROR_SIZE + 1])),
        }
    }

    pub(crate) fn get_curl_easy(&self) -> *mut CURL {
        self.curl_easy.get()
    }

    pub(crate) fn set_error_number(&self, error_number: c_int) {
        self.easy_state.borrow_mut().error_number = error_number;
    }

    pub(crate) fn set_post_fields(&self, post_value: PhpValue) {
        self.easy_state.borrow_mut().post_fields = Some(post_value);
    }

    /// Keeps a `CURLFile` part's source as long as the handle (and its
    /// copies); returns where it lives.
    pub(crate) fn keep_file_part_source(
        &self,
        part_source: Box<FilePartSource>,
    ) -> *mut FilePartSource {
        let free_list = self.easy_state.borrow().free_list.clone();
        let mut free_list = free_list.borrow_mut();
        free_list.file_source_items.push(part_source);
        let kept_source = free_list.file_source_items.last_mut().expect("just pushed");
        &mut **kept_source as *mut FilePartSource
    }

    /// Keeps a MIME structure for `CURLOPT_MIMEPOST`; the previous ones go
    /// when the handle has no copies (php-src's `zend_llist_clean()`).
    pub(crate) fn keep_mime_post(&self, mime_pointer: *mut curl_sys::curl_mime) {
        let is_alone = self.can_free_replaced();
        let free_list = self.easy_state.borrow().free_list.clone();
        let mut free_list = free_list.borrow_mut();
        if is_alone {
            for old_pointer in free_list.mime_items.drain(..) {
                // SAFETY: only this handle used it, and it is replaced now.
                unsafe { curl_sys::curl_mime_free(old_pointer) };
            }
        }
        free_list.mime_items.push(mime_pointer);
    }

    /// Whether a list or MIME structure an option replaces can be freed
    /// now (php-src's `*ch->clone == 1`): no copy of the handle shares it,
    /// and no transfer of the handle runs (a callback, of this handle or of
    /// another one in the same multi handle, may set options while libcurl
    /// still reads the old ones). Otherwise it is kept until the handle is
    /// freed.
    fn can_free_replaced(&self) -> bool {
        Rc::strong_count(&self.easy_state.borrow().free_list) == 1
            && self.transfer_depth.get() == 0
            && self.multi_count.get() == 0
    }

    /// Marks a transfer of the handle as running, for as long as the
    /// guard lives.
    pub(crate) fn enter_transfer(&self) -> TransferGuard<'_> {
        self.transfer_depth.set(self.transfer_depth.get() + 1);
        TransferGuard { easy_payload: self }
    }

    /// Counts the multi handles the handle is added to.
    pub(crate) fn change_multi_count(&self, is_added: bool) {
        let multi_count = self.multi_count.get();
        self.multi_count.set(if is_added {
            multi_count + 1
        } else {
            multi_count.saturating_sub(1)
        });
    }

    fn read_error_text(&self) -> Vec<u8> {
        // SAFETY: libcurl writes the buffer only inside its calls, and
        // none is running while PHP code reads it.
        let error_bytes = unsafe { &*self.error_buffer.get() };
        let end_index = error_bytes
            .iter()
            .position(|&error_byte| error_byte == 0)
            .unwrap_or(curl_sys::CURL_ERROR_SIZE);
        error_bytes[..end_index].to_vec()
    }

    fn clear_error_text(&self) {
        // SAFETY: as in `read_error_text`.
        unsafe { (*self.error_buffer.get()).fill(0) };
    }

    fn get_error_buffer_pointer(&self) -> *mut c_char {
        self.error_buffer.get().cast::<c_char>()
    }

    /// The `CurlHandle` object that holds this payload.
    fn find_own_object(&self) -> Option<ObjectHandle> {
        let object_id = self.object_id.get();
        if object_id != 0
            && let Some(object_handle) = find_live_object(object_id)
            && self.is_payload_of(&object_handle)
        {
            return Some(object_handle);
        }
        for candidate_id in 1..get_object_id_limit() {
            if let Some(object_handle) = find_live_object(candidate_id)
                && self.is_payload_of(&object_handle)
            {
                self.object_id.set(candidate_id);
                return Some(object_handle);
            }
        }
        None
    }

    fn is_payload_of(&self, object_handle: &ObjectHandle) -> bool {
        object_handle
            .get_native_payload()
            .is_some_and(|object_payload| {
                std::ptr::eq(
                    Rc::as_ptr(&object_payload).cast::<u8>(),
                    (self as *const EasyPayload).cast::<u8>(),
                )
            })
    }

    fn get_data_pointer(&self) -> *mut c_void {
        (self as *const EasyPayload).cast_mut().cast::<c_void>()
    }

    /// php-src's `php_curl_call_callback()`: calls a PHP callable with the
    /// handle as its first argument, while the handle is marked as in a
    /// callback.
    fn call_callback(
        &self,
        callable_value: &PhpValue,
        mut argument_items: Vec<PhpValue>,
        should_verify: bool,
    ) -> CallbackOutcome {
        let Some(own_object) = self.find_own_object() else {
            return CallbackOutcome::NotCalled;
        };
        argument_items.insert(0, PhpValue::Object(own_object));
        run_in_context(|native_context| {
            let was_in_callback = self.in_callback.replace(true);
            let call_result = native_context.call_value(callable_value, argument_items);
            self.in_callback.set(was_in_callback);
            match call_result {
                Ok(returned_value) => {
                    if should_verify {
                        verify_handlers(native_context, self, true);
                    }
                    CallbackOutcome::Returned(returned_value)
                }
                Err(native_error) => {
                    let is_fatal = !native_context.is_catchable_error(&native_error);
                    native_context.keep_pending_error(native_error);
                    CallbackOutcome::Failed { is_fatal }
                }
            }
        })
        .unwrap_or(CallbackOutcome::NotCalled)
    }

    /// `(int)` of a callback's result (php-src's `php_curl_get_long()`).
    fn convert_result_to_int(returned_value: &PhpValue) -> i64 {
        if let PhpValue::Int(int_value) = returned_value {
            return *int_value;
        }
        run_in_context(|native_context| native_context.convert_to_int(returned_value)).unwrap_or(0)
    }

    /// Points libcurl's data options at this payload and sets php-src's
    /// defaults (`_php_curl_set_default_options()`).
    fn set_default_options(&self, cainfo_path: Option<&[u8]>) {
        let curl_easy = self.get_curl_easy();
        let data_pointer = self.get_data_pointer();
        // SAFETY: the easy handle is alive; the payload outlives it.
        unsafe {
            curl_sys::curl_easy_setopt(curl_easy, curl_sys::CURLOPT_NOPROGRESS, 1 as c_long);
            curl_sys::curl_easy_setopt(curl_easy, curl_sys::CURLOPT_VERBOSE, 0 as c_long);
            curl_sys::curl_easy_setopt(
                curl_easy,
                curl_sys::CURLOPT_ERRORBUFFER,
                self.get_error_buffer_pointer(),
            );
            curl_sys::curl_easy_setopt(
                curl_easy,
                curl_sys::CURLOPT_WRITEFUNCTION,
                write_body_callback as curl_sys::curl_write_callback,
            );
            curl_sys::curl_easy_setopt(curl_easy, curl_sys::CURLOPT_WRITEDATA, data_pointer);
            curl_sys::curl_easy_setopt(
                curl_easy,
                curl_sys::CURLOPT_READFUNCTION,
                read_body_callback as curl_sys::curl_read_callback,
            );
            curl_sys::curl_easy_setopt(curl_easy, curl_sys::CURLOPT_READDATA, data_pointer);
            curl_sys::curl_easy_setopt(
                curl_easy,
                curl_sys::CURLOPT_HEADERFUNCTION,
                write_header_callback as curl_sys::curl_write_callback,
            );
            curl_sys::curl_easy_setopt(curl_easy, curl_sys::CURLOPT_HEADERDATA, data_pointer);
            curl_sys::curl_easy_setopt(
                curl_easy,
                curl_sys::CURLOPT_DNS_CACHE_TIMEOUT,
                120 as c_long,
            );
            curl_sys::curl_easy_setopt(curl_easy, curl_sys::CURLOPT_MAXREDIRS, 20 as c_long);
            if let Some(cainfo_path) = cainfo_path {
                let cainfo_text = make_c_string(cainfo_path);
                curl_sys::curl_easy_setopt(
                    curl_easy,
                    curl_sys::CURLOPT_CAINFO,
                    cainfo_text.as_ptr(),
                );
            }
        }
    }

    /// php-src's `curl_clone_obj()` and `_php_setup_easy_copy_handlers()`:
    /// a copy of the handle with its options, callables and streams; the
    /// post fields are built again when a context is at hand.
    fn duplicate_payload(
        &self,
        native_context: Option<&mut dyn NativeContext>,
    ) -> Option<Rc<EasyPayload>> {
        let source_easy = self.get_curl_easy();
        if source_easy.is_null() {
            return None;
        }
        // SAFETY: the source handle is alive.
        let copied_easy = unsafe { curl_sys::curl_easy_duphandle(source_easy) };
        if copied_easy.is_null() {
            return None;
        }
        let source_state = self.easy_state.borrow();
        let copy_payload = Rc::new(EasyPayload::create_payload(
            copied_easy,
            source_state.free_list.clone(),
        ));
        {
            let mut copy_state = copy_payload.easy_state.borrow_mut();
            copy_state.write_handler.write_method = source_state.write_handler.write_method;
            copy_state.write_handler.stream_resource =
                source_state.write_handler.stream_resource.clone();
            copy_state.write_handler.callable_value =
                source_state.write_handler.callable_value.clone();
            copy_state.header_handler.write_method = source_state.header_handler.write_method;
            copy_state.header_handler.stream_resource =
                source_state.header_handler.stream_resource.clone();
            copy_state.header_handler.callable_value =
                source_state.header_handler.callable_value.clone();
            copy_state.read_handler.read_method = source_state.read_handler.read_method;
            copy_state.read_handler.stream_resource =
                source_state.read_handler.stream_resource.clone();
            copy_state.read_handler.callable_value =
                source_state.read_handler.callable_value.clone();
            copy_state.stderr_resource = source_state.stderr_resource.clone();
            copy_state.progress_callable = source_state.progress_callable.clone();
            copy_state.xferinfo_callable = source_state.xferinfo_callable.clone();
            copy_state.fnmatch_callable = source_state.fnmatch_callable.clone();
            copy_state.debug_callable = source_state.debug_callable.clone();
            copy_state.prereq_callable = source_state.prereq_callable.clone();
            copy_state.hostkey_callable = source_state.hostkey_callable.clone();
            copy_state.private_data = source_state.private_data.clone();
            if let Some(stderr_resource) = &copy_state.stderr_resource {
                copy_state.stderr_file = stdio_cookie::open_stream_file(stderr_resource);
            }
        }
        let post_fields = source_state.post_fields.clone();
        drop(source_state);
        let data_pointer = copy_payload.get_data_pointer();
        // SAFETY: the copied handle is alive; the copy payload outlives it.
        unsafe {
            curl_sys::curl_easy_setopt(
                copied_easy,
                curl_sys::CURLOPT_ERRORBUFFER,
                copy_payload.get_error_buffer_pointer(),
            );
            curl_sys::curl_easy_setopt(copied_easy, curl_sys::CURLOPT_WRITEDATA, data_pointer);
            curl_sys::curl_easy_setopt(copied_easy, curl_sys::CURLOPT_READDATA, data_pointer);
            curl_sys::curl_easy_setopt(copied_easy, curl_sys::CURLOPT_HEADERDATA, data_pointer);
            curl_sys::curl_easy_setopt(copied_easy, curl_sys::CURLOPT_XFERINFODATA, data_pointer);
            curl_sys::curl_easy_setopt(copied_easy, curl_sys::CURLOPT_FNMATCH_DATA, data_pointer);
            curl_sys::curl_easy_setopt(copied_easy, curl_sys::CURLOPT_DEBUGDATA, data_pointer);
            curl_sys::curl_easy_setopt(copied_easy, curl_sys::CURLOPT_PREREQDATA, data_pointer);
            curl_sys::curl_easy_setopt(
                copied_easy,
                curl_sys::CURLOPT_SSH_HOSTKEYDATA,
                data_pointer,
            );
            let stderr_file = copy_payload.easy_state.borrow().stderr_file;
            if !stderr_file.is_null() {
                curl_sys::curl_easy_setopt(copied_easy, curl_sys::CURLOPT_STDERR, stderr_file);
            }
        }
        if let Some(PhpValue::Array(post_array)) = &post_fields {
            match native_context {
                Some(native_context) => {
                    let post_value = PhpValue::Array(post_array.clone());
                    match build_mime_post(native_context, &copy_payload, &post_value, post_array) {
                        Ok(true) => {}
                        _ => return None,
                    }
                }
                // Built before the copy's first transfer, when an engine
                // is at hand (`rebuild_pending_post`).
                None => *copy_payload.pending_post.borrow_mut() = Some(post_array.clone()),
            }
        }
        Some(copy_payload)
    }
}

impl Drop for EasyPayload {
    /// php-src's `curl_free_obj()`.
    fn drop(&mut self) {
        let curl_easy = self.curl_easy.replace(std::ptr::null_mut());
        if curl_easy.is_null() {
            return;
        }
        self.is_closing.set(true);
        // SAFETY: the handle is freed once; callbacks libcurl makes while
        // freeing it see `is_closing`.
        unsafe { curl_sys::curl_easy_cleanup(curl_easy) };
        let stderr_file = std::mem::replace(
            &mut self.easy_state.get_mut().stderr_file,
            std::ptr::null_mut(),
        );
        stdio_cookie::close_stream_file(stderr_file);
    }
}

impl ObjectPayload for EasyPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        let Ok(mut easy_state) = self.easy_state.try_borrow_mut() else {
            return Vec::new();
        };
        let mut owned_items = Vec::new();
        let mut take_value = |slot_value: &mut Option<PhpValue>| {
            if let Some(owned_value) = slot_value.take() {
                owned_items.push(owned_value);
            }
        };
        take_value(&mut easy_state.write_handler.callable_value);
        take_value(&mut easy_state.header_handler.callable_value);
        take_value(&mut easy_state.read_handler.callable_value);
        take_value(&mut easy_state.progress_callable);
        take_value(&mut easy_state.xferinfo_callable);
        take_value(&mut easy_state.fnmatch_callable);
        take_value(&mut easy_state.debug_callable);
        take_value(&mut easy_state.prereq_callable);
        take_value(&mut easy_state.hostkey_callable);
        take_value(&mut easy_state.post_fields);
        take_value(&mut easy_state.private_data);
        if let Some(share_object) = easy_state.share_object.take() {
            owned_items.push(PhpValue::Object(share_object));
        }
        owned_items
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn describe_construct_error(&self) -> Option<String> {
        Some("Cannot directly construct CurlHandle, use curl_init() instead".to_string())
    }

    fn is_int_cast_to_id(&self) -> bool {
        true
    }

    fn clone_payload(&self) -> Option<Rc<dyn ObjectPayload>> {
        // A `clone` has no engine at hand to build the post fields again;
        // libcurl's copy keeps using the same parts.
        let copy_payload: Rc<dyn ObjectPayload> = match self.duplicate_payload(None) {
            Some(copy_payload) => copy_payload,
            None => create_unset_payload(),
        };
        Some(copy_payload)
    }
}

/// The data of a `CurlHandle` made without `curl_init()` (`new` refuses
/// it; this is never used for a transfer).
pub(crate) fn create_unset_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(EasyPayload::create_payload(
        std::ptr::null_mut(),
        Rc::new(RefCell::new(CurlFreeList::default())),
    ))
}

/// Runs `easy_use` with the `CurlHandle` of argument 0.
fn run_with_easy_argument(
    native_context: &mut dyn NativeContext,
    easy_use: impl FnOnce(&mut dyn NativeContext, &EasyPayload, &ObjectHandle) -> NativeResult,
) -> NativeResult {
    let PhpValue::Object(handle_object) = native_context.read_argument(0).resolve_reference()
    else {
        return Ok(PhpValue::Null);
    };
    let Some(object_payload) = handle_object.get_native_payload() else {
        return Ok(PhpValue::Null);
    };
    let Some(easy_payload) = object_payload.as_any().downcast_ref::<EasyPayload>() else {
        return Ok(PhpValue::Null);
    };
    if easy_payload.get_curl_easy().is_null() {
        return Err(create_error(
            "CurlHandle object is not initialized".to_string(),
        ));
    }
    easy_use(native_context, easy_payload, &handle_object)
}

/// The value of `curl.cainfo` (or `openssl.cafile`, which comes first).
fn find_cainfo_path(native_context: &dyn NativeContext) -> Option<Vec<u8>> {
    ["openssl.cafile", "curl.cainfo"]
        .into_iter()
        .filter_map(|setting_name| native_context.read_ini_value(setting_name))
        .map(|setting_value| setting_value.get_byte_slice().to_vec())
        .find(|setting_bytes| !setting_bytes.is_empty())
}

/// php-src's `_php_curl_verify_handlers()`: a stream given to the handle
/// that was closed since is dropped, with a warning when `should_report`.
pub(crate) fn verify_handlers(
    native_context: &mut dyn NativeContext,
    easy_payload: &EasyPayload,
    should_report: bool,
) {
    let is_gone = |stream_resource: &Option<ResourceHandle>| {
        stream_resource.as_ref().is_some_and(|stream_resource| {
            PhpStream::find_resource_stream(stream_resource).is_none()
        })
    };
    let curl_easy = easy_payload.get_curl_easy();
    let data_pointer = easy_payload.get_data_pointer();
    let mut warning_items = Vec::new();
    {
        let Ok(mut easy_state) = easy_payload.easy_state.try_borrow_mut() else {
            return;
        };
        if is_gone(&easy_state.stderr_resource) {
            warning_items.push("CURLOPT_STDERR resource has gone away, resetting to stderr");
            easy_state.stderr_resource = None;
            // SAFETY: the handle is alive; NULL makes libcurl use stderr.
            unsafe {
                curl_sys::curl_easy_setopt(
                    curl_easy,
                    curl_sys::CURLOPT_STDERR,
                    std::ptr::null_mut::<libc::FILE>(),
                )
            };
            let stderr_file = std::mem::replace(&mut easy_state.stderr_file, std::ptr::null_mut());
            stdio_cookie::close_stream_file(stderr_file);
        }
        if is_gone(&easy_state.read_handler.stream_resource) {
            warning_items.push("CURLOPT_INFILE resource has gone away, resetting to default");
            easy_state.read_handler.stream_resource = None;
            // SAFETY: the handle is alive; the payload outlives it.
            unsafe {
                curl_sys::curl_easy_setopt(curl_easy, curl_sys::CURLOPT_READDATA, data_pointer)
            };
        }
        if is_gone(&easy_state.header_handler.stream_resource) {
            warning_items.push("CURLOPT_WRITEHEADER resource has gone away, resetting to default");
            easy_state.header_handler.stream_resource = None;
            easy_state.header_handler.write_method = WriteMethod::IgnoreData;
            // SAFETY: as above.
            unsafe {
                curl_sys::curl_easy_setopt(curl_easy, curl_sys::CURLOPT_HEADERDATA, data_pointer)
            };
        }
        if is_gone(&easy_state.write_handler.stream_resource) {
            warning_items.push("CURLOPT_FILE resource has gone away, resetting to default");
            easy_state.write_handler.stream_resource = None;
            easy_state.write_handler.write_method = WriteMethod::StandardOutput;
            // SAFETY: as above.
            unsafe {
                curl_sys::curl_easy_setopt(curl_easy, curl_sys::CURLOPT_WRITEDATA, data_pointer)
            };
        }
    }
    if should_report {
        for warning_text in warning_items {
            native_context.report_warning(warning_text);
        }
    }
}

/// Builds the MIME parts a `clone` was left to build, before it transfers.
pub(crate) fn rebuild_pending_post(
    native_context: &mut dyn NativeContext,
    easy_payload: &EasyPayload,
) -> Result<(), NativeError> {
    let Some(post_array) = easy_payload.pending_post.borrow_mut().take() else {
        return Ok(());
    };
    let post_value = PhpValue::Array(post_array.clone());
    build_mime_post(native_context, easy_payload, &post_value, &post_array)?;
    Ok(())
}

/// php-src's `_php_curl_cleanup_handle()`: forgets the last transfer.
pub(crate) fn cleanup_last_transfer(easy_payload: &EasyPayload) {
    {
        let mut easy_state = easy_payload.easy_state.borrow_mut();
        easy_state.write_handler.buffer_bytes = Vec::new();
        easy_state.header_out = None;
        easy_state.error_number = 0;
    }
    easy_payload.clear_error_text();
}

/// `curl_init()`.
pub(crate) fn run_curl_init(native_context: &mut dyn NativeContext) -> NativeResult {
    let url_value = native_context.read_optional_string_argument(0);
    if !curl_sys::ensure_global_init() {
        native_context.report_warning("Could not initialize a new cURL handle");
        return Ok(PhpValue::Bool(false));
    }
    // SAFETY: plain libcurl call.
    let curl_easy = unsafe { curl_sys::curl_easy_init() };
    if curl_easy.is_null() {
        native_context.report_warning("Could not initialize a new cURL handle");
        return Ok(PhpValue::Bool(false));
    }
    let easy_payload = Rc::new(EasyPayload::create_payload(
        curl_easy,
        Rc::new(RefCell::new(CurlFreeList::default())),
    ));
    let handle_object = match native_context.create_bare_object("CurlHandle") {
        Ok(handle_object) => handle_object,
        Err(native_error) => {
            drop(easy_payload);
            return Err(native_error);
        }
    };
    easy_payload.object_id.set(handle_object.get_object_id());
    let cainfo_path = find_cainfo_path(native_context);
    easy_payload.set_default_options(cainfo_path.as_deref());
    handle_object.set_native_payload(easy_payload.clone());
    if let Some(url_value) = url_value
        && !set_url_option(native_context, &easy_payload, url_value.get_byte_slice())?
    {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Object(handle_object))
}

/// php-src's `php_curl_option_str()`.
fn set_string_option(
    native_context: &mut dyn NativeContext,
    easy_payload: &EasyPayload,
    curl_option: i64,
    option_bytes: &[u8],
) -> Result<bool, NativeError> {
    if option_bytes.contains(&0) {
        return Err(NativeError::create_value_error(format!(
            "{}(): cURL option must not contain any null bytes",
            native_context.get_function_name()
        )));
    }
    let option_text = make_c_string(option_bytes);
    // SAFETY: the handle is alive; libcurl copies string options.
    let curl_error = unsafe {
        curl_sys::curl_easy_setopt(
            easy_payload.get_curl_easy(),
            curl_option as c_int,
            option_text.as_ptr(),
        )
    };
    easy_payload.set_error_number(curl_error);
    Ok(curl_error == curl_sys::CURLE_OK)
}

/// php-src's `php_curl_option_url()`.
fn set_url_option(
    native_context: &mut dyn NativeContext,
    easy_payload: &EasyPayload,
    url_bytes: &[u8],
) -> Result<bool, NativeError> {
    set_string_option(native_context, easy_payload, CURLOPT_URL, url_bytes)
}

/// php-src's `php_curl_set_callable_handler()`: `Ok(None)` for null,
/// the `TypeError` for a value that can't be called.
fn read_callable_option(
    native_context: &mut dyn NativeContext,
    option_value: &PhpValue,
    is_array_config: bool,
    option_name: &str,
) -> Result<Option<PhpValue>, NativeError> {
    if matches!(option_value, PhpValue::Null) {
        return Ok(None);
    }
    if !native_context.check_callable(option_value) {
        let problem_text = describe_callable_problem(native_context, option_value);
        let (argument_number, parameter_name) = if is_array_config {
            (2, "options")
        } else {
            (3, "value")
        };
        return Err(native_context.create_argument_error(
            "TypeError",
            argument_number,
            parameter_name,
            &format!("must be a valid callback for option {option_name}, {problem_text}"),
        ));
    }
    Ok(Some(option_value.clone()))
}

fn set_long_option(curl_easy: *mut CURL, curl_option: i64, long_value: i64) -> c_int {
    // SAFETY: the handle is alive; a long option takes a `long`.
    unsafe { curl_sys::curl_easy_setopt(curl_easy, curl_option as c_int, long_value as c_long) }
}

/// The options php-src passes to libcurl as a `long`.
fn is_long_option(curl_option: i64) -> bool {
    matches!(
        curl_option,
        CURLOPT_AUTOREFERER
            | CURLOPT_BUFFERSIZE
            | CURLOPT_CONNECTTIMEOUT
            | CURLOPT_COOKIESESSION
            | CURLOPT_CRLF
            | CURLOPT_DNS_CACHE_TIMEOUT
            | CURLOPT_FAILONERROR
            | CURLOPT_FILETIME
            | CURLOPT_FORBID_REUSE
            | CURLOPT_FRESH_CONNECT
            | CURLOPT_FTP_USE_EPRT
            | CURLOPT_FTP_USE_EPSV
            | CURLOPT_HEADER
            | CURLOPT_HTTPGET
            | CURLOPT_HTTPPROXYTUNNEL
            | CURLOPT_HTTP_VERSION
            | CURLOPT_INFILESIZE
            | CURLOPT_LOW_SPEED_LIMIT
            | CURLOPT_LOW_SPEED_TIME
            | CURLOPT_MAXCONNECTS
            | CURLOPT_MAXREDIRS
            | CURLOPT_NETRC
            | CURLOPT_NOBODY
            | CURLOPT_NOPROGRESS
            | CURLOPT_NOSIGNAL
            | CURLOPT_PORT
            | CURLOPT_POST
            | CURLOPT_PROXYPORT
            | CURLOPT_PROXYTYPE
            | CURLOPT_PUT
            | CURLOPT_RESUME_FROM
            | CURLOPT_SSLVERSION
            | CURLOPT_SSL_VERIFYPEER
            | CURLOPT_TIMECONDITION
            | CURLOPT_TIMEOUT
            | CURLOPT_TIMEVALUE
            | CURLOPT_TRANSFERTEXT
            | CURLOPT_UNRESTRICTED_AUTH
            | CURLOPT_UPLOAD
            | CURLOPT_VERBOSE
            | CURLOPT_HTTPAUTH
            | CURLOPT_FTP_CREATE_MISSING_DIRS
            | CURLOPT_PROXYAUTH
            | CURLOPT_SERVER_RESPONSE_TIMEOUT
            | CURLOPT_IPRESOLVE
            | CURLOPT_MAXFILESIZE
            | CURLOPT_TCP_NODELAY
            | CURLOPT_FTPSSLAUTH
            | CURLOPT_IGNORE_CONTENT_LENGTH
            | CURLOPT_FTP_SKIP_PASV_IP
            | CURLOPT_FTP_FILEMETHOD
            | CURLOPT_CONNECT_ONLY
            | CURLOPT_LOCALPORT
            | CURLOPT_LOCALPORTRANGE
            | CURLOPT_SSL_SESSIONID_CACHE
            | CURLOPT_FTP_SSL_CCC
            | CURLOPT_SSH_AUTH_TYPES
            | CURLOPT_CONNECTTIMEOUT_MS
            | CURLOPT_HTTP_CONTENT_DECODING
            | CURLOPT_HTTP_TRANSFER_DECODING
            | CURLOPT_TIMEOUT_MS
            | CURLOPT_NEW_DIRECTORY_PERMS
            | CURLOPT_NEW_FILE_PERMS
            | CURLOPT_USE_SSL
            | CURLOPT_APPEND
            | CURLOPT_DIRLISTONLY
            | CURLOPT_PROXY_TRANSFER_MODE
            | CURLOPT_ADDRESS_SCOPE
            | CURLOPT_CERTINFO
            | CURLOPT_PROTOCOLS
            | CURLOPT_REDIR_PROTOCOLS
            | CURLOPT_SOCKS5_GSSAPI_NEC
            | CURLOPT_TFTP_BLKSIZE
            | CURLOPT_FTP_USE_PRET
            | CURLOPT_RTSP_CLIENT_CSEQ
            | CURLOPT_RTSP_REQUEST
            | CURLOPT_RTSP_SERVER_CSEQ
            | CURLOPT_WILDCARDMATCH
            | CURLOPT_GSSAPI_DELEGATION
            | CURLOPT_ACCEPTTIMEOUT_MS
            | CURLOPT_SSL_OPTIONS
            | CURLOPT_TCP_KEEPALIVE
            | CURLOPT_TCP_KEEPIDLE
            | CURLOPT_TCP_KEEPINTVL
            | CURLOPT_SASL_IR
            | CURLOPT_EXPECT_100_TIMEOUT_MS
            | CURLOPT_SSL_ENABLE_ALPN
            | CURLOPT_SSL_ENABLE_NPN
            | CURLOPT_HEADEROPT
            | CURLOPT_SSL_VERIFYSTATUS
            | CURLOPT_PATH_AS_IS
            | CURLOPT_SSL_FALSESTART
            | CURLOPT_PIPEWAIT
            | CURLOPT_STREAM_WEIGHT
            | CURLOPT_TFTP_NO_OPTIONS
            | CURLOPT_TCP_FASTOPEN
            | CURLOPT_KEEP_SENDING_ON_ERROR
            | CURLOPT_PROXY_SSL_OPTIONS
            | CURLOPT_PROXY_SSL_VERIFYHOST
            | CURLOPT_PROXY_SSL_VERIFYPEER
            | CURLOPT_PROXY_SSLVERSION
            | CURLOPT_SUPPRESS_CONNECT_HEADERS
            | CURLOPT_SOCKS5_AUTH
            | CURLOPT_SSH_COMPRESSION
            | CURLOPT_HAPPY_EYEBALLS_TIMEOUT_MS
            | CURLOPT_DNS_SHUFFLE_ADDRESSES
            | CURLOPT_HAPROXYPROTOCOL
            | CURLOPT_DISALLOW_USERNAME_IN_URL
            | CURLOPT_UPKEEP_INTERVAL_MS
            | CURLOPT_UPLOAD_BUFFERSIZE
            | CURLOPT_HTTP09_ALLOWED
            | CURLOPT_ALTSVC_CTRL
            | CURLOPT_MAXAGE_CONN
            | CURLOPT_MAIL_RCPT_ALLLOWFAILS
            | CURLOPT_HSTS_CTRL
            | CURLOPT_DOH_SSL_VERIFYHOST
            | CURLOPT_DOH_SSL_VERIFYPEER
            | CURLOPT_DOH_SSL_VERIFYSTATUS
            | CURLOPT_MAXLIFETIME_CONN
            | CURLOPT_MIME_OPTIONS
            | CURLOPT_WS_OPTIONS
            | CURLOPT_CA_CACHE_TIMEOUT
            | CURLOPT_QUICK_EXIT
            | CURLOPT_TCP_KEEPCNT
            | CURLOPT_FOLLOWLOCATION
    )
}

/// The options php-src passes to libcurl as a string.
fn is_string_option(curl_option: i64) -> bool {
    matches!(
        curl_option,
        CURLOPT_CAINFO
            | CURLOPT_CAPATH
            | CURLOPT_COOKIE
            | CURLOPT_EGDSOCKET
            | CURLOPT_INTERFACE
            | CURLOPT_PROXY
            | CURLOPT_PROXYUSERPWD
            | CURLOPT_REFERER
            | CURLOPT_SSLCERTTYPE
            | CURLOPT_SSLENGINE
            | CURLOPT_SSLENGINE_DEFAULT
            | CURLOPT_SSLKEY
            | CURLOPT_SSLKEYPASSWD
            | CURLOPT_SSLKEYTYPE
            | CURLOPT_SSL_CIPHER_LIST
            | CURLOPT_USERAGENT
            | CURLOPT_COOKIELIST
            | CURLOPT_FTP_ALTERNATIVE_TO_USER
            | CURLOPT_SSH_HOST_PUBLIC_KEY_MD5
            | CURLOPT_PROXYPASSWORD
            | CURLOPT_PROXYUSERNAME
            | CURLOPT_NOPROXY
            | CURLOPT_SOCKS5_GSSAPI_SERVICE
            | CURLOPT_MAIL_FROM
            | CURLOPT_RTSP_STREAM_URI
            | CURLOPT_RTSP_TRANSPORT
            | CURLOPT_TLSAUTH_TYPE
            | CURLOPT_TLSAUTH_PASSWORD
            | CURLOPT_TLSAUTH_USERNAME
            | CURLOPT_TRANSFER_ENCODING
            | CURLOPT_DNS_SERVERS
            | CURLOPT_MAIL_AUTH
            | CURLOPT_LOGIN_OPTIONS
            | CURLOPT_PINNEDPUBLICKEY
            | CURLOPT_PROXY_SERVICE_NAME
            | CURLOPT_SERVICE_NAME
            | CURLOPT_DEFAULT_PROTOCOL
            | CURLOPT_PRE_PROXY
            | CURLOPT_PROXY_CAINFO
            | CURLOPT_PROXY_CAPATH
            | CURLOPT_PROXY_CRLFILE
            | CURLOPT_PROXY_KEYPASSWD
            | CURLOPT_PROXY_PINNEDPUBLICKEY
            | CURLOPT_PROXY_SSL_CIPHER_LIST
            | CURLOPT_PROXY_SSLCERT
            | CURLOPT_PROXY_SSLCERTTYPE
            | CURLOPT_PROXY_SSLKEY
            | CURLOPT_PROXY_SSLKEYTYPE
            | CURLOPT_PROXY_TLSAUTH_PASSWORD
            | CURLOPT_PROXY_TLSAUTH_TYPE
            | CURLOPT_PROXY_TLSAUTH_USERNAME
            | CURLOPT_ABSTRACT_UNIX_SOCKET
            | CURLOPT_REQUEST_TARGET
            | CURLOPT_PROXY_TLS13_CIPHERS
            | CURLOPT_TLS13_CIPHERS
            | CURLOPT_ALTSVC
            | CURLOPT_SASL_AUTHZID
            | CURLOPT_PROXY_ISSUERCERT
            | CURLOPT_SSL_EC_CURVES
            | CURLOPT_AWS_SIGV4
            | CURLOPT_SSH_HOST_PUBLIC_KEY_SHA256
            | CURLOPT_PROTOCOLS_STR
            | CURLOPT_REDIR_PROTOCOLS_STR
            // The options of files, which php-src checks against
            // open_basedir first (nphp has no open_basedir).
            | CURLOPT_COOKIEFILE
            | CURLOPT_COOKIEJAR
            | CURLOPT_RANDOM_FILE
            | CURLOPT_SSLCERT
            | CURLOPT_NETRC_FILE
            | CURLOPT_SSH_PRIVATE_KEYFILE
            | CURLOPT_SSH_PUBLIC_KEYFILE
            | CURLOPT_CRLFILE
            | CURLOPT_ISSUERCERT
            | CURLOPT_SSH_KNOWNHOSTS
    )
}

/// The string options php-src sets to NULL for a null value.
fn is_nullable_string_option(curl_option: i64) -> bool {
    matches!(
        curl_option,
        CURLOPT_CUSTOMREQUEST
            | CURLOPT_FTPPORT
            | CURLOPT_RANGE
            | CURLOPT_FTP_ACCOUNT
            | CURLOPT_RTSP_SESSION_ID
            | CURLOPT_ACCEPT_ENCODING
            | CURLOPT_DNS_INTERFACE
            | CURLOPT_DNS_LOCAL_IP4
            | CURLOPT_DNS_LOCAL_IP6
            | CURLOPT_XOAUTH2_BEARER
            | CURLOPT_UNIX_SOCKET_PATH
            | CURLOPT_DOH_URL
            | CURLOPT_HSTS
            | CURLOPT_KRBLEVEL
            | CURLOPT_USERPWD
            | CURLOPT_USERNAME
            | CURLOPT_PASSWORD
            | CURLOPT_SSL_SIGNATURE_ALGORITHMS
    )
}

/// The name php-src's error gives a list option.
fn find_list_option_name(curl_option: i64) -> Option<&'static str> {
    Some(match curl_option {
        CURLOPT_HTTPHEADER => "CURLOPT_HTTPHEADER",
        CURLOPT_QUOTE => "CURLOPT_QUOTE",
        CURLOPT_HTTP200ALIASES => "CURLOPT_HTTP200ALIASES",
        CURLOPT_POSTQUOTE => "CURLOPT_POSTQUOTE",
        CURLOPT_PREQUOTE => "CURLOPT_PREQUOTE",
        CURLOPT_TELNETOPTIONS => "CURLOPT_TELNETOPTIONS",
        CURLOPT_MAIL_RCPT => "CURLOPT_MAIL_RCPT",
        CURLOPT_RESOLVE => "CURLOPT_RESOLVE",
        CURLOPT_PROXYHEADER => "CURLOPT_PROXYHEADER",
        CURLOPT_CONNECT_TO => "CURLOPT_CONNECT_TO",
        _ => return None,
    })
}

/// php-src's `_php_curl_setopt()`: `Ok(false)` for php-src's `FAILURE`
/// without an exception.
pub(crate) fn set_easy_option(
    native_context: &mut dyn NativeContext,
    easy_payload: &EasyPayload,
    curl_option: i64,
    option_value: &PhpValue,
    is_array_config: bool,
) -> Result<bool, NativeError> {
    let curl_easy = easy_payload.get_curl_easy();
    let data_pointer = easy_payload.get_data_pointer();
    let option_value = option_value.resolve_reference();
    let mut curl_error = curl_sys::CURLE_OK;
    match curl_option {
        CURLOPT_WRITEFUNCTION | CURLOPT_HEADERFUNCTION | CURLOPT_READFUNCTION => {
            let (option_name, default_write) = match curl_option {
                CURLOPT_WRITEFUNCTION => ("CURLOPT_WRITEFUNCTION", WriteMethod::StandardOutput),
                CURLOPT_HEADERFUNCTION => ("CURLOPT_HEADERFUNCTION", WriteMethod::IgnoreData),
                _ => ("CURLOPT_READFUNCTION", WriteMethod::StandardOutput),
            };
            let callable_result =
                read_callable_option(native_context, &option_value, is_array_config, option_name);
            let mut easy_state = easy_payload.easy_state.borrow_mut();
            let new_callable = callable_result.as_ref().ok().cloned().flatten();
            let has_callable = new_callable.is_some();
            if curl_option == CURLOPT_READFUNCTION {
                easy_state.read_handler.callable_value = new_callable;
                easy_state.read_handler.read_method = if has_callable {
                    ReadMethod::UserCallback
                } else {
                    ReadMethod::DirectStream
                };
            } else {
                let write_handler = if curl_option == CURLOPT_WRITEFUNCTION {
                    &mut easy_state.write_handler
                } else {
                    &mut easy_state.header_handler
                };
                write_handler.callable_value = new_callable;
                write_handler.write_method = if has_callable {
                    WriteMethod::UserCallback
                } else {
                    default_write
                };
            }
            // php-src saves the (successful) error code only when a
            // callable was set.
            if has_callable {
                easy_state.error_number = curl_sys::CURLE_OK;
            }
            drop(easy_state);
            callable_result?;
            return Ok(true);
        }
        CURLOPT_PROGRESSFUNCTION
        | CURLOPT_XFERINFOFUNCTION
        | CURLOPT_FNMATCH_FUNCTION
        | CURLOPT_DEBUGFUNCTION
        | CURLOPT_PREREQFUNCTION
        | CURLOPT_SSH_HOSTKEYFUNCTION => {
            let option_name = match curl_option {
                CURLOPT_PROGRESSFUNCTION => "CURLOPT_PROGRESSFUNCTION",
                CURLOPT_XFERINFOFUNCTION => "CURLOPT_XFERINFOFUNCTION",
                CURLOPT_FNMATCH_FUNCTION => "CURLOPT_FNMATCH_FUNCTION",
                CURLOPT_DEBUGFUNCTION => "CURLOPT_DEBUGFUNCTION",
                CURLOPT_PREREQFUNCTION => "CURLOPT_PREREQFUNCTION",
                _ => "CURLOPT_SSH_HOSTKEYFUNCTION",
            };
            let callable_result =
                read_callable_option(native_context, &option_value, is_array_config, option_name);
            let new_callable = callable_result.as_ref().ok().cloned().flatten();
            {
                let mut easy_state = easy_payload.easy_state.borrow_mut();
                let callable_slot = match curl_option {
                    CURLOPT_PROGRESSFUNCTION => &mut easy_state.progress_callable,
                    CURLOPT_XFERINFOFUNCTION => &mut easy_state.xferinfo_callable,
                    CURLOPT_FNMATCH_FUNCTION => &mut easy_state.fnmatch_callable,
                    CURLOPT_DEBUGFUNCTION => &mut easy_state.debug_callable,
                    CURLOPT_PREREQFUNCTION => &mut easy_state.prereq_callable,
                    _ => &mut easy_state.hostkey_callable,
                };
                *callable_slot = new_callable;
            }
            callable_result?;
            // SAFETY: the handle is alive; the payload outlives it.
            unsafe {
                match curl_option {
                    CURLOPT_PROGRESSFUNCTION => {
                        curl_sys::curl_easy_setopt(
                            curl_easy,
                            curl_sys::CURLOPT_PROGRESSFUNCTION,
                            report_progress_callback as curl_sys::curl_progress_callback,
                        );
                        curl_sys::curl_easy_setopt(
                            curl_easy,
                            curl_sys::CURLOPT_XFERINFODATA,
                            data_pointer,
                        );
                    }
                    CURLOPT_XFERINFOFUNCTION => {
                        curl_sys::curl_easy_setopt(
                            curl_easy,
                            curl_sys::CURLOPT_XFERINFOFUNCTION,
                            report_xferinfo_callback as curl_sys::curl_xferinfo_callback,
                        );
                        curl_sys::curl_easy_setopt(
                            curl_easy,
                            curl_sys::CURLOPT_XFERINFODATA,
                            data_pointer,
                        );
                    }
                    CURLOPT_FNMATCH_FUNCTION => {
                        curl_sys::curl_easy_setopt(
                            curl_easy,
                            curl_sys::CURLOPT_FNMATCH_FUNCTION,
                            match_name_callback as curl_sys::curl_fnmatch_callback,
                        );
                        curl_sys::curl_easy_setopt(
                            curl_easy,
                            curl_sys::CURLOPT_FNMATCH_DATA,
                            data_pointer,
                        );
                    }
                    CURLOPT_DEBUGFUNCTION => {
                        curl_sys::curl_easy_setopt(
                            curl_easy,
                            curl_sys::CURLOPT_DEBUGFUNCTION,
                            report_debug_callback as curl_sys::curl_debug_callback,
                        );
                        curl_sys::curl_easy_setopt(
                            curl_easy,
                            curl_sys::CURLOPT_DEBUGDATA,
                            data_pointer,
                        );
                    }
                    CURLOPT_PREREQFUNCTION => {
                        curl_sys::curl_easy_setopt(
                            curl_easy,
                            curl_sys::CURLOPT_PREREQFUNCTION,
                            check_prereq_callback as curl_sys::curl_prereq_callback,
                        );
                        curl_sys::curl_easy_setopt(
                            curl_easy,
                            curl_sys::CURLOPT_PREREQDATA,
                            data_pointer,
                        );
                    }
                    _ => {
                        curl_sys::curl_easy_setopt(
                            curl_easy,
                            curl_sys::CURLOPT_SSH_HOSTKEYFUNCTION,
                            check_hostkey_callback
                                as unsafe extern "C" fn(
                                    *mut c_void,
                                    c_int,
                                    *const c_char,
                                    usize,
                                ) -> c_int,
                        );
                        curl_sys::curl_easy_setopt(
                            curl_easy,
                            curl_sys::CURLOPT_SSH_HOSTKEYDATA,
                            data_pointer,
                        );
                    }
                }
            }
        }
        CURLOPT_SSL_VERIFYHOST => {
            let long_value = native_context.convert_to_int(&option_value);
            if long_value == 1 {
                native_context.report_notice(
                    "CURLOPT_SSL_VERIFYHOST no longer accepts the value 1, value 2 will be used instead",
                );
                curl_error = set_long_option(curl_easy, curl_option, 2);
            } else {
                curl_error = set_long_option(curl_easy, curl_option, long_value);
            }
        }
        _ if is_long_option(curl_option) => {
            let long_value = native_context.convert_to_int(&option_value);
            curl_error = set_long_option(curl_easy, curl_option, long_value);
        }
        CURLOPT_SAFE_UPLOAD => {
            if !native_context.convert_to_bool(&option_value) {
                return Err(NativeError::create_value_error(format!(
                    "{}(): Disabling safe uploads is no longer supported",
                    native_context.get_function_name()
                )));
            }
        }
        _ if is_string_option(curl_option) => {
            let option_text = native_context.convert_to_string(&option_value)?;
            return set_string_option(
                native_context,
                easy_payload,
                curl_option,
                option_text.get_byte_slice(),
            );
        }
        _ if is_nullable_string_option(curl_option) => {
            if matches!(option_value, PhpValue::Null) {
                // SAFETY: the handle is alive; NULL resets the option.
                curl_error = unsafe {
                    curl_sys::curl_easy_setopt(
                        curl_easy,
                        curl_option as c_int,
                        std::ptr::null::<c_char>(),
                    )
                };
            } else {
                let option_text = native_context.convert_to_string(&option_value)?;
                return set_string_option(
                    native_context,
                    easy_payload,
                    curl_option,
                    option_text.get_byte_slice(),
                );
            }
        }
        CURLOPT_PRIVATE => {
            easy_payload.easy_state.borrow_mut().private_data = Some(option_value);
            return Ok(true);
        }
        CURLOPT_URL => {
            let url_text = native_context.convert_to_string(&option_value)?;
            return set_url_option(native_context, easy_payload, url_text.get_byte_slice());
        }
        CURLOPT_FILE | CURLOPT_INFILE | CURLOPT_STDERR | CURLOPT_WRITEHEADER => {
            return set_stream_option(native_context, easy_payload, curl_option, &option_value);
        }
        _ if find_list_option_name(curl_option).is_some() => {
            let PhpValue::Array(list_array) = &option_value else {
                return Err(NativeError::create_type_error(format!(
                    "{}(): The {} option must have an array value",
                    native_context.get_function_name(),
                    find_list_option_name(curl_option).unwrap_or_default()
                )));
            };
            let mut slist_pointer: *mut curl_sys::curl_slist = std::ptr::null_mut();
            for (_, entry_value) in list_array.iterate_entry_items() {
                let entry_text =
                    match native_context.convert_to_string(&entry_value.resolve_reference()) {
                        Ok(entry_text) => entry_text,
                        Err(native_error) => {
                            // SAFETY: the list was never given to libcurl.
                            unsafe { curl_sys::curl_slist_free_all(slist_pointer) };
                            return Err(native_error);
                        }
                    };
                let entry_c_text = make_c_string(entry_text.get_byte_slice());
                // SAFETY: libcurl copies the string into a new list node.
                let new_pointer =
                    unsafe { curl_sys::curl_slist_append(slist_pointer, entry_c_text.as_ptr()) };
                if new_pointer.is_null() {
                    // SAFETY: as above.
                    unsafe { curl_sys::curl_slist_free_all(slist_pointer) };
                    native_context.report_warning("Could not build curl_slist");
                    return Ok(false);
                }
                slist_pointer = new_pointer;
            }
            if !slist_pointer.is_null() {
                let can_free = easy_payload.can_free_replaced();
                let free_list = easy_payload.easy_state.borrow().free_list.clone();
                let is_alone = Rc::strong_count(&free_list) == 2;
                let mut free_list = free_list.borrow_mut();
                if is_alone {
                    if let Some(slot_index) = free_list
                        .slist_items
                        .iter()
                        .position(|(slot_option, _)| *slot_option == Some(curl_option))
                    {
                        let (_, old_pointer) = free_list.slist_items.remove(slot_index);
                        if can_free {
                            // SAFETY: replaced below; only this handle used
                            // it, and no transfer reads it.
                            unsafe { curl_sys::curl_slist_free_all(old_pointer) };
                        } else {
                            free_list.slist_items.push((None, old_pointer));
                        }
                    }
                    free_list
                        .slist_items
                        .push((Some(curl_option), slist_pointer));
                } else {
                    free_list.slist_items.push((None, slist_pointer));
                }
            }
            // SAFETY: the list is kept in the free list.
            curl_error = unsafe {
                curl_sys::curl_easy_setopt(curl_easy, curl_option as c_int, slist_pointer)
            };
        }
        CURLOPT_BINARYTRANSFER | CURLOPT_DNS_USE_GLOBAL_CACHE => {}
        CURLOPT_POSTFIELDS => {
            if let PhpValue::Array(post_array) = &option_value {
                if post_array.get_length() == 0 {
                    // SAFETY: the handle is alive; an empty static string.
                    unsafe {
                        curl_sys::curl_easy_setopt(
                            curl_easy,
                            curl_sys::CURLOPT_POSTFIELDS,
                            c"".as_ptr(),
                        );
                        curl_error = curl_sys::curl_easy_setopt(
                            curl_easy,
                            curl_sys::CURLOPT_POSTFIELDSIZE,
                            0 as c_long,
                        );
                    }
                } else {
                    return build_mime_post(
                        native_context,
                        easy_payload,
                        &option_value,
                        post_array,
                    );
                }
            } else {
                let post_text = native_context.convert_to_string(&option_value)?;
                let post_bytes = post_text.get_byte_slice();
                // SAFETY: COPYPOSTFIELDS copies `POSTFIELDSIZE` bytes.
                unsafe {
                    curl_sys::curl_easy_setopt(
                        curl_easy,
                        curl_sys::CURLOPT_POSTFIELDSIZE,
                        post_bytes.len() as c_long,
                    );
                    curl_error = curl_sys::curl_easy_setopt(
                        curl_easy,
                        curl_sys::CURLOPT_COPYPOSTFIELDS,
                        post_bytes.as_ptr().cast::<c_char>(),
                    );
                }
            }
        }
        CURLOPT_RETURNTRANSFER => {
            let is_returned = native_context.convert_to_bool(&option_value);
            easy_payload
                .easy_state
                .borrow_mut()
                .write_handler
                .write_method = if is_returned {
                WriteMethod::ReturnBuffer
            } else {
                WriteMethod::StandardOutput
            };
        }
        CURLOPT_INFILESIZE_LARGE
        | CURLOPT_MAX_RECV_SPEED_LARGE
        | CURLOPT_MAX_SEND_SPEED_LARGE
        | CURLOPT_MAXFILESIZE_LARGE
        | CURLOPT_TIMEVALUE_LARGE => {
            let long_value = native_context.convert_to_int(&option_value);
            // SAFETY: the handle is alive; these take a curl_off_t.
            curl_error = unsafe {
                curl_sys::curl_easy_setopt(
                    curl_easy,
                    curl_option as c_int,
                    long_value as curl_sys::curl_off_t,
                )
            };
        }
        CURLOPT_POSTREDIR => {
            let long_value = native_context.convert_to_int(&option_value);
            curl_error = set_long_option(curl_easy, curl_option, long_value & CURL_REDIR_POST_ALL);
        }
        CURLINFO_HEADER_OUT => {
            if easy_payload.easy_state.borrow().debug_callable.is_some() {
                return Err(NativeError::create_value_error(
                    "CURLINFO_HEADER_OUT option must not be set when the CURLOPT_DEBUGFUNCTION option is set",
                ));
            }
            let is_on = native_context.convert_to_bool(&option_value);
            // SAFETY: the handle is alive; the payload outlives it.
            unsafe {
                if is_on {
                    curl_sys::curl_easy_setopt(
                        curl_easy,
                        curl_sys::CURLOPT_DEBUGFUNCTION,
                        report_debug_callback as curl_sys::curl_debug_callback,
                    );
                    curl_sys::curl_easy_setopt(
                        curl_easy,
                        curl_sys::CURLOPT_DEBUGDATA,
                        data_pointer,
                    );
                    curl_sys::curl_easy_setopt(curl_easy, curl_sys::CURLOPT_VERBOSE, 1 as c_long);
                } else {
                    curl_sys::curl_easy_setopt(
                        curl_easy,
                        curl_sys::CURLOPT_DEBUGFUNCTION,
                        std::ptr::null::<c_void>(),
                    );
                    curl_sys::curl_easy_setopt(
                        curl_easy,
                        curl_sys::CURLOPT_DEBUGDATA,
                        std::ptr::null::<c_void>(),
                    );
                    curl_sys::curl_easy_setopt(curl_easy, curl_sys::CURLOPT_VERBOSE, 0 as c_long);
                }
            }
        }
        CURLOPT_SHARE => {
            if let PhpValue::Object(share_object) = &option_value
                && let Some(share_payload) = share_object.get_native_payload()
                && let Some(share_payload) = share_payload.as_any().downcast_ref::<SharePayload>()
            {
                // SAFETY: the share handle lives as long as its object,
                // which this handle keeps.
                unsafe {
                    curl_sys::curl_easy_setopt(
                        curl_easy,
                        curl_sys::CURLOPT_SHARE,
                        share_payload.get_curl_share(),
                    )
                };
                easy_payload.easy_state.borrow_mut().share_object = Some(share_object.clone());
            }
        }
        CURLOPT_ISSUERCERT_BLOB
        | CURLOPT_PROXY_ISSUERCERT_BLOB
        | CURLOPT_PROXY_SSLCERT_BLOB
        | CURLOPT_PROXY_SSLKEY_BLOB
        | CURLOPT_SSLCERT_BLOB
        | CURLOPT_SSLKEY_BLOB
        | CURLOPT_CAINFO_BLOB
        | CURLOPT_PROXY_CAINFO_BLOB => {
            let blob_text = native_context.convert_to_string(&option_value)?;
            let blob_bytes = blob_text.get_byte_slice();
            let mut curl_blob = curl_sys::curl_blob {
                data: blob_bytes.as_ptr().cast_mut().cast::<c_void>(),
                len: blob_bytes.len(),
                flags: curl_sys::CURL_BLOB_COPY,
            };
            // SAFETY: libcurl copies the blob (CURL_BLOB_COPY).
            curl_error = unsafe {
                curl_sys::curl_easy_setopt(
                    curl_easy,
                    curl_option as c_int,
                    &mut curl_blob as *mut curl_sys::curl_blob,
                )
            };
        }
        _ => {
            let error_text = if is_array_config {
                "must contain only valid cURL options"
            } else {
                "is not a valid cURL option"
            };
            easy_payload.set_error_number(curl_sys::CURLE_UNKNOWN_OPTION);
            return Err(native_context.create_argument_error(
                "ValueError",
                2,
                if is_array_config { "options" } else { "option" },
                error_text,
            ));
        }
    }
    easy_payload.set_error_number(curl_error);
    Ok(curl_error == curl_sys::CURLE_OK)
}

/// `CURLOPT_FILE`, `CURLOPT_INFILE`, `CURLOPT_STDERR` and
/// `CURLOPT_WRITEHEADER`: a stream, or null for the default.
fn set_stream_option(
    native_context: &mut dyn NativeContext,
    easy_payload: &EasyPayload,
    curl_option: i64,
    option_value: &PhpValue,
) -> Result<bool, NativeError> {
    let mut stream_resource = None;
    let mut is_writable = false;
    if !matches!(option_value, PhpValue::Null) {
        let PhpValue::Resource(resource_handle) = option_value else {
            return Err(NativeError::create_type_error(format!(
                "{}(): supplied argument is not a valid File-Handle resource",
                native_context.get_function_name()
            )));
        };
        let Some(php_stream) = PhpStream::find_resource_stream(resource_handle) else {
            return Err(NativeError::create_type_error(format!(
                "{}(): supplied resource is not a valid File-Handle resource",
                native_context.get_function_name()
            )));
        };
        let mode_bytes = php_stream.get_mode_text();
        is_writable = mode_bytes.first() != Some(&b'r') || mode_bytes.get(1) == Some(&b'+');
        stream_resource = Some(resource_handle.clone());
    }
    let curl_easy = easy_payload.get_curl_easy();
    let writable_error = || {
        NativeError::create_value_error(format!(
            "{}(): The provided file handle must be writable",
            native_context.get_function_name()
        ))
    };
    let mut easy_state = easy_payload.easy_state.borrow_mut();
    match curl_option {
        CURLOPT_FILE | CURLOPT_WRITEHEADER => {
            let (write_handler, default_method) = if curl_option == CURLOPT_FILE {
                (&mut easy_state.write_handler, WriteMethod::StandardOutput)
            } else {
                (&mut easy_state.header_handler, WriteMethod::IgnoreData)
            };
            match stream_resource {
                None => {
                    write_handler.stream_resource = None;
                    write_handler.write_method = default_method;
                }
                Some(_) if !is_writable => return Err(writable_error()),
                Some(stream_resource) => {
                    write_handler.stream_resource = Some(stream_resource);
                    write_handler.write_method = WriteMethod::FileStream;
                }
            }
        }
        CURLOPT_INFILE => {
            easy_state.read_handler.stream_resource = stream_resource;
        }
        _ => {
            if stream_resource.is_some() && !is_writable {
                return Err(writable_error());
            }
            let new_file = match &stream_resource {
                Some(stream_resource) => stdio_cookie::open_stream_file(stream_resource),
                None => std::ptr::null_mut(),
            };
            // SAFETY: the handle is alive; NULL makes libcurl use stderr,
            // and the old FILE is closed only once libcurl stops using it.
            let curl_error = unsafe {
                curl_sys::curl_easy_setopt(curl_easy, curl_sys::CURLOPT_STDERR, new_file)
            };
            let old_file = std::mem::replace(&mut easy_state.stderr_file, new_file);
            stdio_cookie::close_stream_file(old_file);
            easy_state.stderr_resource = stream_resource;
            easy_state.error_number = curl_error;
            return Ok(curl_error == curl_sys::CURLE_OK);
        }
    }
    easy_state.error_number = curl_sys::CURLE_OK;
    Ok(true)
}

/// `curl_setopt()`.
pub(crate) fn run_curl_setopt(native_context: &mut dyn NativeContext) -> NativeResult {
    let curl_option = native_context.read_int_argument(1);
    let option_value = native_context.read_argument(2);
    run_with_easy_argument(native_context, |native_context, easy_payload, _| {
        let is_set = set_easy_option(
            native_context,
            easy_payload,
            curl_option,
            &option_value,
            false,
        )?;
        Ok(PhpValue::Bool(is_set))
    })
}

/// `curl_setopt_array()`.
pub(crate) fn run_curl_setopt_array(native_context: &mut dyn NativeContext) -> NativeResult {
    let option_array = native_context.read_array_argument(1);
    run_with_easy_argument(native_context, |native_context, easy_payload, _| {
        for (option_key, option_value) in option_array.iterate_entry_items() {
            let nphp_ext_api::ArrayKey::Int(curl_option) = option_key else {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    2,
                    "options",
                    "contains an invalid cURL option",
                ));
            };
            if !set_easy_option(
                native_context,
                easy_payload,
                curl_option,
                option_value,
                true,
            )? {
                return Ok(PhpValue::Bool(false));
            }
        }
        Ok(PhpValue::Bool(true))
    })
}

/// `curl_exec()`.
pub(crate) fn run_curl_exec(native_context: &mut dyn NativeContext) -> NativeResult {
    run_with_easy_argument(native_context, |native_context, easy_payload, _| {
        rebuild_pending_post(native_context, easy_payload)?;
        verify_handlers(native_context, easy_payload, true);
        cleanup_last_transfer(easy_payload);
        let curl_easy = easy_payload.get_curl_easy();
        native_context.flush_standard_output();
        let transfer_guard = easy_payload.enter_transfer();
        // SAFETY: the handle is alive (its object is the argument).
        let curl_error = run_with_context(native_context, || unsafe {
            curl_sys::curl_easy_perform(curl_easy)
        });
        drop(transfer_guard);
        easy_payload.set_error_number(curl_error);
        if curl_error != curl_sys::CURLE_OK {
            easy_payload
                .easy_state
                .borrow_mut()
                .write_handler
                .buffer_bytes = Vec::new();
            return Ok(PhpValue::Bool(false));
        }
        let stderr_resource = easy_payload.easy_state.borrow().stderr_resource.clone();
        if let Some(stderr_resource) = stderr_resource
            && let Some(php_stream) = PhpStream::find_resource_stream(&stderr_resource)
        {
            php_stream.flush_stream(native_context);
        }
        let easy_state = easy_payload.easy_state.borrow();
        if easy_state.write_handler.write_method == WriteMethod::ReturnBuffer {
            return Ok(make_string_value(&easy_state.write_handler.buffer_bytes));
        }
        Ok(PhpValue::Bool(true))
    })
}

/// php-src's `create_certinfo()`.
fn add_certinfo_items(
    native_context: &mut dyn NativeContext,
    certinfo_pointer: *const curl_sys::curl_certinfo,
    list_array: &mut PhpArray,
) {
    if certinfo_pointer.is_null() {
        return;
    }
    // SAFETY: libcurl's certificate list, alive until the next transfer.
    let certinfo = unsafe { &*certinfo_pointer };
    for cert_index in 0..certinfo.num_of_certs.max(0) as usize {
        let mut cert_array = PhpArray::create_empty();
        // SAFETY: `num_of_certs` lists.
        let mut slist_pointer = unsafe { *certinfo.certinfo.add(cert_index) };
        while !slist_pointer.is_null() {
            // SAFETY: a list node with a NUL-terminated string.
            let (entry_bytes, next_pointer) =
                unsafe { (read_c_bytes((*slist_pointer).data), (*slist_pointer).next) };
            let head_bytes = &entry_bytes[..entry_bytes.len().min(63)];
            match head_bytes.iter().position(|&entry_byte| entry_byte == b':') {
                Some(colon_index) => cert_array.set_value(
                    nphp_ext_api::ArrayKey::create_from_string(head_bytes[..colon_index].into()),
                    make_string_value(&entry_bytes[colon_index + 1..]),
                ),
                None => native_context
                    .report_warning("Could not extract hash key from certificate info"),
            }
            slist_pointer = next_pointer;
        }
        let _ = list_array.push_value(PhpValue::Array(cert_array));
    }
}

fn read_string_info(curl_easy: *mut CURL, info_id: c_int) -> Option<*const c_char> {
    let mut text_pointer: *const c_char = std::ptr::null();
    // SAFETY: a string info writes a `char *`.
    let curl_error = unsafe { curl_sys::curl_easy_getinfo(curl_easy, info_id, &mut text_pointer) };
    (curl_error == curl_sys::CURLE_OK).then_some(text_pointer)
}

fn read_long_info(curl_easy: *mut CURL, info_id: c_int) -> Option<i64> {
    let mut long_value: c_long = 0;
    // SAFETY: a long info writes a `long`.
    let curl_error = unsafe { curl_sys::curl_easy_getinfo(curl_easy, info_id, &mut long_value) };
    (curl_error == curl_sys::CURLE_OK).then_some(long_value as i64)
}

fn read_double_info(curl_easy: *mut CURL, info_id: c_int) -> Option<f64> {
    let mut double_value: c_double = 0.0;
    // SAFETY: a double info writes a `double`.
    let curl_error = unsafe { curl_sys::curl_easy_getinfo(curl_easy, info_id, &mut double_value) };
    (curl_error == curl_sys::CURLE_OK).then_some(double_value)
}

fn read_offset_info(curl_easy: *mut CURL, info_id: c_int) -> Option<i64> {
    let mut offset_value: curl_sys::curl_off_t = 0;
    // SAFETY: an off_t info writes a `curl_off_t`.
    let curl_error = unsafe { curl_sys::curl_easy_getinfo(curl_easy, info_id, &mut offset_value) };
    (curl_error == curl_sys::CURLE_OK).then_some(offset_value)
}

fn read_certinfo(curl_easy: *mut CURL) -> Option<*const curl_sys::curl_certinfo> {
    let mut certinfo_pointer: *const curl_sys::curl_certinfo = std::ptr::null();
    // SAFETY: CURLINFO_CERTINFO writes a `struct curl_certinfo *`.
    let curl_error = unsafe {
        curl_sys::curl_easy_getinfo(curl_easy, CURLINFO_CERTINFO as c_int, &mut certinfo_pointer)
    };
    (curl_error == curl_sys::CURLE_OK).then_some(certinfo_pointer)
}

/// The entries of `curl_getinfo()` without an option, in php-src's order.
#[derive(Clone, Copy)]
enum InfoEntry {
    StringOrNull(&'static str, i64),
    Text(&'static str, i64),
    Long(&'static str, i64),
    Double(&'static str, i64),
    Offset(&'static str, i64),
    CertList,
    HeaderOut,
}

const INFO_ENTRY_ITEMS: &[InfoEntry] = &[
    InfoEntry::Text("url", CURLINFO_EFFECTIVE_URL),
    InfoEntry::StringOrNull("content_type", CURLINFO_CONTENT_TYPE),
    InfoEntry::Long("http_code", CURLINFO_HTTP_CODE),
    InfoEntry::Long("header_size", CURLINFO_HEADER_SIZE),
    InfoEntry::Long("request_size", CURLINFO_REQUEST_SIZE),
    InfoEntry::Long("filetime", CURLINFO_FILETIME),
    InfoEntry::Long("ssl_verify_result", CURLINFO_SSL_VERIFYRESULT),
    InfoEntry::Long("redirect_count", CURLINFO_REDIRECT_COUNT),
    InfoEntry::Double("total_time", CURLINFO_TOTAL_TIME),
    InfoEntry::Double("namelookup_time", CURLINFO_NAMELOOKUP_TIME),
    InfoEntry::Double("connect_time", CURLINFO_CONNECT_TIME),
    InfoEntry::Double("pretransfer_time", CURLINFO_PRETRANSFER_TIME),
    InfoEntry::Double("size_upload", CURLINFO_SIZE_UPLOAD),
    InfoEntry::Double("size_download", CURLINFO_SIZE_DOWNLOAD),
    InfoEntry::Double("speed_download", CURLINFO_SPEED_DOWNLOAD),
    InfoEntry::Double("speed_upload", CURLINFO_SPEED_UPLOAD),
    InfoEntry::Double("download_content_length", CURLINFO_CONTENT_LENGTH_DOWNLOAD),
    InfoEntry::Double("upload_content_length", CURLINFO_CONTENT_LENGTH_UPLOAD),
    InfoEntry::Double("starttransfer_time", CURLINFO_STARTTRANSFER_TIME),
    InfoEntry::Double("redirect_time", CURLINFO_REDIRECT_TIME),
    InfoEntry::Text("redirect_url", CURLINFO_REDIRECT_URL),
    InfoEntry::Text("primary_ip", CURLINFO_PRIMARY_IP),
    InfoEntry::CertList,
    InfoEntry::Long("primary_port", CURLINFO_PRIMARY_PORT),
    InfoEntry::Text("local_ip", CURLINFO_LOCAL_IP),
    InfoEntry::Long("local_port", CURLINFO_LOCAL_PORT),
    InfoEntry::Long("http_version", CURLINFO_HTTP_VERSION),
    InfoEntry::Long("protocol", CURLINFO_PROTOCOL),
    InfoEntry::Long("ssl_verifyresult", CURLINFO_PROXY_SSL_VERIFYRESULT),
    InfoEntry::Text("scheme", CURLINFO_SCHEME),
    InfoEntry::Offset("appconnect_time_us", CURLINFO_APPCONNECT_TIME_T),
    InfoEntry::Offset("queue_time_us", CURLINFO_QUEUE_TIME_T),
    InfoEntry::Offset("connect_time_us", CURLINFO_CONNECT_TIME_T),
    InfoEntry::Offset("namelookup_time_us", CURLINFO_NAMELOOKUP_TIME_T),
    InfoEntry::Offset("pretransfer_time_us", CURLINFO_PRETRANSFER_TIME_T),
    InfoEntry::Offset("redirect_time_us", CURLINFO_REDIRECT_TIME_T),
    InfoEntry::Offset("starttransfer_time_us", CURLINFO_STARTTRANSFER_TIME_T),
    InfoEntry::Offset("posttransfer_time_us", CURLINFO_POSTTRANSFER_TIME_T),
    InfoEntry::Offset("total_time_us", CURLINFO_TOTAL_TIME_T),
    InfoEntry::HeaderOut,
    InfoEntry::Text("effective_method", CURLINFO_EFFECTIVE_METHOD),
    InfoEntry::Text("capath", CURLINFO_CAPATH),
    InfoEntry::Text("cainfo", CURLINFO_CAINFO),
    InfoEntry::Long("used_proxy", CURLINFO_USED_PROXY),
    InfoEntry::Long("httpauth_used", CURLINFO_HTTPAUTH_USED),
    InfoEntry::Long("proxyauth_used", CURLINFO_PROXYAUTH_USED),
    InfoEntry::Offset("conn_id", CURLINFO_CONN_ID),
];

/// `curl_getinfo()`.
pub(crate) fn run_curl_getinfo(native_context: &mut dyn NativeContext) -> NativeResult {
    let info_option = native_context.read_optional_int_argument(1);
    run_with_easy_argument(native_context, |native_context, easy_payload, _| {
        let curl_easy = easy_payload.get_curl_easy();
        let Some(info_option) = info_option else {
            let mut result_array = PhpArray::create_empty();
            for info_entry in INFO_ENTRY_ITEMS {
                match *info_entry {
                    InfoEntry::StringOrNull(entry_name, info_id) => {
                        if let Some(text_pointer) = read_string_info(curl_easy, info_id as c_int) {
                            let entry_value = if text_pointer.is_null() {
                                PhpValue::Null
                            } else {
                                make_string_value(&read_c_bytes(text_pointer))
                            };
                            result_array.set_value(entry_name.into(), entry_value);
                        }
                    }
                    InfoEntry::Text(entry_name, info_id) => {
                        if let Some(text_pointer) = read_string_info(curl_easy, info_id as c_int) {
                            result_array.set_value(
                                entry_name.into(),
                                make_string_value(&read_c_bytes(text_pointer)),
                            );
                        }
                    }
                    InfoEntry::Long(entry_name, info_id) => {
                        if let Some(long_value) = read_long_info(curl_easy, info_id as c_int) {
                            result_array.set_value(entry_name.into(), PhpValue::Int(long_value));
                        }
                    }
                    InfoEntry::Double(entry_name, info_id) => {
                        if let Some(double_value) = read_double_info(curl_easy, info_id as c_int) {
                            result_array
                                .set_value(entry_name.into(), PhpValue::Float(double_value));
                        }
                    }
                    InfoEntry::Offset(entry_name, info_id) => {
                        if let Some(offset_value) = read_offset_info(curl_easy, info_id as c_int) {
                            result_array.set_value(entry_name.into(), PhpValue::Int(offset_value));
                        }
                    }
                    InfoEntry::CertList => {
                        if let Some(certinfo_pointer) = read_certinfo(curl_easy) {
                            let mut list_array = PhpArray::create_empty();
                            add_certinfo_items(native_context, certinfo_pointer, &mut list_array);
                            result_array.set_value("certinfo".into(), PhpValue::Array(list_array));
                        }
                    }
                    InfoEntry::HeaderOut => {
                        if let Some(header_bytes) = &easy_payload.easy_state.borrow().header_out {
                            result_array.set_value(
                                "request_header".into(),
                                make_string_value(header_bytes),
                            );
                        }
                    }
                }
            }
            return Ok(PhpValue::Array(result_array));
        };
        match info_option {
            CURLINFO_HEADER_OUT => Ok(match &easy_payload.easy_state.borrow().header_out {
                Some(header_bytes) => make_string_value(header_bytes),
                None => PhpValue::Bool(false),
            }),
            CURLINFO_CERTINFO => match read_certinfo(curl_easy) {
                Some(certinfo_pointer) => {
                    let mut list_array = PhpArray::create_empty();
                    add_certinfo_items(native_context, certinfo_pointer, &mut list_array);
                    Ok(PhpValue::Array(list_array))
                }
                None => Ok(PhpValue::Bool(false)),
            },
            CURLINFO_PRIVATE => Ok(easy_payload
                .easy_state
                .borrow()
                .private_data
                .clone()
                .unwrap_or(PhpValue::Bool(false))),
            _ => {
                let Ok(info_id) = c_int::try_from(info_option) else {
                    return Ok(PhpValue::Bool(false));
                };
                Ok(match info_id & curl_sys::CURLINFO_TYPEMASK {
                    curl_sys::CURLINFO_STRING => match read_string_info(curl_easy, info_id) {
                        Some(text_pointer) if !text_pointer.is_null() => {
                            make_string_value(&read_c_bytes(text_pointer))
                        }
                        _ => PhpValue::Bool(false),
                    },
                    curl_sys::CURLINFO_LONG => read_long_info(curl_easy, info_id)
                        .map_or(PhpValue::Bool(false), PhpValue::Int),
                    curl_sys::CURLINFO_DOUBLE => read_double_info(curl_easy, info_id)
                        .map_or(PhpValue::Bool(false), PhpValue::Float),
                    curl_sys::CURLINFO_SLIST => {
                        let mut slist_pointer: *mut curl_sys::curl_slist = std::ptr::null_mut();
                        // SAFETY: an slist info writes a `struct curl_slist *`
                        // the caller frees.
                        let curl_error = unsafe {
                            curl_sys::curl_easy_getinfo(curl_easy, info_id, &mut slist_pointer)
                        };
                        if curl_error != curl_sys::CURLE_OK {
                            return Ok(PhpValue::Bool(false));
                        }
                        let mut list_array = PhpArray::create_empty();
                        let mut node_pointer = slist_pointer;
                        // SAFETY: walks and frees the list libcurl made.
                        unsafe {
                            while !node_pointer.is_null() {
                                let _ = list_array.push_value(make_string_value(&read_c_bytes(
                                    (*node_pointer).data,
                                )));
                                node_pointer = (*node_pointer).next;
                            }
                            curl_sys::curl_slist_free_all(slist_pointer);
                        }
                        PhpValue::Array(list_array)
                    }
                    curl_sys::CURLINFO_OFF_T => read_offset_info(curl_easy, info_id)
                        .map_or(PhpValue::Bool(false), PhpValue::Int),
                    _ => PhpValue::Bool(false),
                })
            }
        }
    })
}

/// `curl_error()`.
pub(crate) fn run_curl_error(native_context: &mut dyn NativeContext) -> NativeResult {
    run_with_easy_argument(native_context, |_, easy_payload, _| {
        let error_number = easy_payload.easy_state.borrow().error_number;
        if error_number == 0 {
            return Ok(make_string_value(b""));
        }
        let error_text = easy_payload.read_error_text();
        if !error_text.is_empty() {
            return Ok(make_string_value(&error_text));
        }
        // SAFETY: curl_easy_strerror() returns a static string.
        Ok(make_string_value(&read_c_bytes(unsafe {
            curl_sys::curl_easy_strerror(error_number)
        })))
    })
}

/// `curl_errno()`.
pub(crate) fn run_curl_errno(native_context: &mut dyn NativeContext) -> NativeResult {
    run_with_easy_argument(native_context, |_, easy_payload, _| {
        Ok(PhpValue::Int(i64::from(
            easy_payload.easy_state.borrow().error_number,
        )))
    })
}

/// `curl_close()`: nothing since PHP 8.0, except inside a callback.
pub(crate) fn run_curl_close(native_context: &mut dyn NativeContext) -> NativeResult {
    run_with_easy_argument(native_context, |native_context, easy_payload, _| {
        if easy_payload.in_callback.get() {
            return Err(create_error(format!(
                "{}(): Attempt to close cURL handle from a callback",
                native_context.get_function_name()
            )));
        }
        Ok(PhpValue::Null)
    })
}

/// `curl_strerror()`.
pub(crate) fn run_curl_strerror(native_context: &mut dyn NativeContext) -> NativeResult {
    // php-src passes the int on as a `CURLcode`, cutting it to an int.
    let error_code = native_context.read_int_argument(0) as c_int;
    // SAFETY: curl_easy_strerror() returns a static string.
    let text_pointer = unsafe { curl_sys::curl_easy_strerror(error_code) };
    if text_pointer.is_null() {
        return Ok(PhpValue::Null);
    }
    Ok(make_string_value(&read_c_bytes(text_pointer)))
}

/// `curl_reset()`.
pub(crate) fn run_curl_reset(native_context: &mut dyn NativeContext) -> NativeResult {
    run_with_easy_argument(native_context, |native_context, easy_payload, _| {
        if easy_payload.in_callback.get() {
            return Err(create_error(format!(
                "{}(): Attempt to reset cURL handle from a callback",
                native_context.get_function_name()
            )));
        }
        let curl_easy = easy_payload.get_curl_easy();
        // SAFETY: the handle is alive; no transfer runs.
        run_with_context(native_context, || unsafe {
            curl_sys::curl_easy_reset(curl_easy)
        });
        let old_file = {
            let mut easy_state = easy_payload.easy_state.borrow_mut();
            easy_state.write_handler.stream_resource = None;
            easy_state.write_handler.write_method = WriteMethod::StandardOutput;
            easy_state.header_handler.stream_resource = None;
            easy_state.header_handler.write_method = WriteMethod::IgnoreData;
            easy_state.read_handler.stream_resource = None;
            easy_state.read_handler.read_method = ReadMethod::DirectStream;
            easy_state.stderr_resource = None;
            easy_state.progress_callable = None;
            easy_state.xferinfo_callable = None;
            easy_state.fnmatch_callable = None;
            easy_state.debug_callable = None;
            easy_state.prereq_callable = None;
            easy_state.hostkey_callable = None;
            std::mem::replace(&mut easy_state.stderr_file, std::ptr::null_mut())
        };
        stdio_cookie::close_stream_file(old_file);
        let cainfo_path = find_cainfo_path(native_context);
        easy_payload.set_default_options(cainfo_path.as_deref());
        Ok(PhpValue::Null)
    })
}

/// `curl_copy_handle()`.
pub(crate) fn run_curl_copy_handle(native_context: &mut dyn NativeContext) -> NativeResult {
    let PhpValue::Object(handle_object) = native_context.read_argument(0).resolve_reference()
    else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(object_payload) = handle_object.get_native_payload() else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(easy_payload) = object_payload.as_any().downcast_ref::<EasyPayload>() else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(copy_payload) = easy_payload.duplicate_payload(Some(native_context)) else {
        native_context.report_warning("Cannot duplicate cURL handle");
        return Ok(PhpValue::Bool(false));
    };
    let copy_object = native_context.create_bare_object("CurlHandle")?;
    copy_payload.object_id.set(copy_object.get_object_id());
    copy_object.set_native_payload(copy_payload);
    Ok(PhpValue::Object(copy_object))
}

/// `curl_escape()`.
pub(crate) fn run_curl_escape(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(1);
    run_with_easy_argument(native_context, |_, easy_payload, _| {
        let source_bytes = source_text.get_byte_slice();
        let Ok(source_length) = c_int::try_from(source_bytes.len()) else {
            return Ok(PhpValue::Bool(false));
        };
        // SAFETY: the handle is alive; the result is freed with curl_free().
        unsafe {
            let escaped_pointer = curl_sys::curl_easy_escape(
                easy_payload.get_curl_easy(),
                source_bytes.as_ptr().cast::<c_char>(),
                source_length,
            );
            if escaped_pointer.is_null() {
                return Ok(PhpValue::Bool(false));
            }
            let escaped_bytes = read_c_bytes(escaped_pointer);
            curl_sys::curl_free(escaped_pointer.cast());
            Ok(make_string_value(&escaped_bytes))
        }
    })
}

/// `curl_unescape()`.
pub(crate) fn run_curl_unescape(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(1);
    run_with_easy_argument(native_context, |_, easy_payload, _| {
        let source_bytes = source_text.get_byte_slice();
        let Ok(source_length) = c_int::try_from(source_bytes.len()) else {
            return Ok(PhpValue::Bool(false));
        };
        let mut output_length: c_int = 0;
        // SAFETY: the handle is alive; the result has `output_length` bytes
        // and is freed with curl_free().
        unsafe {
            let output_pointer = curl_sys::curl_easy_unescape(
                easy_payload.get_curl_easy(),
                source_bytes.as_ptr().cast::<c_char>(),
                source_length,
                &mut output_length,
            );
            if output_pointer.is_null() {
                return Ok(PhpValue::Bool(false));
            }
            let output_bytes = std::slice::from_raw_parts(
                output_pointer.cast::<u8>(),
                output_length.max(0) as usize,
            )
            .to_vec();
            curl_sys::curl_free(output_pointer.cast());
            Ok(make_string_value(&output_bytes))
        }
    })
}

/// `curl_pause()`.
pub(crate) fn run_curl_pause(native_context: &mut dyn NativeContext) -> NativeResult {
    let pause_flags = native_context.read_int_argument(1);
    run_with_easy_argument(native_context, |native_context, easy_payload, _| {
        let curl_easy = easy_payload.get_curl_easy();
        // SAFETY: the handle is alive; unpausing may run callbacks.
        let pause_result = run_with_context(native_context, || unsafe {
            curl_sys::curl_easy_pause(curl_easy, pause_flags as c_int)
        });
        Ok(PhpValue::Int(i64::from(pause_result)))
    })
}

/// `curl_upkeep()`.
pub(crate) fn run_curl_upkeep(native_context: &mut dyn NativeContext) -> NativeResult {
    run_with_easy_argument(native_context, |native_context, easy_payload, _| {
        let curl_easy = easy_payload.get_curl_easy();
        // SAFETY: the handle is alive.
        let curl_error = run_with_context(native_context, || unsafe {
            curl_sys::curl_easy_upkeep(curl_easy)
        });
        easy_payload.set_error_number(curl_error);
        Ok(PhpValue::Bool(curl_error == curl_sys::CURLE_OK))
    })
}

/// The payload libcurl passes back to a callback; `None` while the handle
/// is freed.
///
/// # Safety
///
/// `data_pointer` must be the pointer this module gave libcurl.
unsafe fn find_callback_payload<'payload>(
    data_pointer: *mut c_void,
) -> Option<&'payload EasyPayload> {
    if data_pointer.is_null() {
        return None;
    }
    // SAFETY: libcurl passes back the payload pointer it was given, which
    // outlives the easy handle.
    let easy_payload = unsafe { &*(data_pointer as *const EasyPayload) };
    (!easy_payload.is_closing.get()).then_some(easy_payload)
}

/// php-src's `curl_write()`.
unsafe extern "C" fn write_body_callback(
    data_pointer: *mut c_char,
    item_size: usize,
    item_count: usize,
    payload_pointer: *mut c_void,
) -> usize {
    let data_length = item_size.saturating_mul(item_count);
    // SAFETY: libcurl passes the payload pointer and `data_length` bytes.
    let (easy_payload, data_bytes) = unsafe {
        let Some(easy_payload) = find_callback_payload(payload_pointer) else {
            return data_length;
        };
        let data_bytes = if data_length == 0 {
            &[][..]
        } else {
            std::slice::from_raw_parts(data_pointer.cast::<u8>(), data_length)
        };
        (easy_payload, data_bytes)
    };
    let Ok(mut easy_state) = easy_payload.easy_state.try_borrow_mut() else {
        return data_length;
    };
    match easy_state.write_handler.write_method {
        WriteMethod::StandardOutput => {
            drop(easy_state);
            write_to_output(data_bytes);
            data_length
        }
        WriteMethod::FileStream => {
            let stream_resource = easy_state.write_handler.stream_resource.clone();
            drop(easy_state);
            write_to_stream(stream_resource.as_ref(), data_bytes)
        }
        WriteMethod::ReturnBuffer => {
            if easy_state
                .write_handler
                .buffer_bytes
                .try_reserve(data_length)
                .is_err()
            {
                return curl_sys::CURL_WRITEFUNC_ERROR;
            }
            easy_state
                .write_handler
                .buffer_bytes
                .extend_from_slice(data_bytes);
            data_length
        }
        WriteMethod::UserCallback => {
            let Some(callable_value) = easy_state.write_handler.callable_value.clone() else {
                return data_length;
            };
            drop(easy_state);
            match easy_payload.call_callback(
                &callable_value,
                vec![make_string_value(data_bytes)],
                true,
            ) {
                CallbackOutcome::Returned(returned_value) => {
                    EasyPayload::convert_result_to_int(&returned_value) as usize
                }
                CallbackOutcome::Failed { is_fatal: true } => 0,
                _ => data_length,
            }
        }
        WriteMethod::IgnoreData => data_length,
    }
}

/// php-src's `PHPWRITE()`: the script's output, sent at once, so it keeps
/// its order with what libcurl writes to the standard error itself (the
/// verbose log), as PHP's unbuffered output does.
fn write_to_output(data_bytes: &[u8]) {
    run_in_context(|native_context| {
        native_context.write_output(data_bytes);
        native_context.flush_standard_output();
    });
}

/// `fwrite()` to a stream given as `CURLOPT_FILE` or `CURLOPT_WRITEHEADER`.
fn write_to_stream(stream_resource: Option<&ResourceHandle>, data_bytes: &[u8]) -> usize {
    let Some(php_stream) = stream_resource.and_then(PhpStream::find_resource_stream) else {
        return 0;
    };
    run_in_context(|native_context| php_stream.write_bytes(native_context, data_bytes))
        .flatten()
        .unwrap_or(0)
}

/// php-src's `curl_write_header()`.
unsafe extern "C" fn write_header_callback(
    data_pointer: *mut c_char,
    item_size: usize,
    item_count: usize,
    payload_pointer: *mut c_void,
) -> usize {
    let data_length = item_size.saturating_mul(item_count);
    // SAFETY: libcurl passes the payload pointer and `data_length` bytes.
    let (easy_payload, data_bytes) = unsafe {
        let Some(easy_payload) = find_callback_payload(payload_pointer) else {
            return data_length;
        };
        let data_bytes = if data_length == 0 {
            &[][..]
        } else {
            std::slice::from_raw_parts(data_pointer.cast::<u8>(), data_length)
        };
        (easy_payload, data_bytes)
    };
    let Ok(mut easy_state) = easy_payload.easy_state.try_borrow_mut() else {
        return data_length;
    };
    match easy_state.header_handler.write_method {
        WriteMethod::StandardOutput => {
            if easy_state.write_handler.write_method == WriteMethod::ReturnBuffer && data_length > 0
            {
                easy_state
                    .write_handler
                    .buffer_bytes
                    .extend_from_slice(data_bytes);
            } else {
                drop(easy_state);
                write_to_output(data_bytes);
            }
            data_length
        }
        WriteMethod::FileStream => {
            let stream_resource = easy_state.header_handler.stream_resource.clone();
            drop(easy_state);
            write_to_stream(stream_resource.as_ref(), data_bytes)
        }
        WriteMethod::UserCallback => {
            let Some(callable_value) = easy_state.header_handler.callable_value.clone() else {
                return data_length;
            };
            drop(easy_state);
            match easy_payload.call_callback(
                &callable_value,
                vec![make_string_value(data_bytes)],
                true,
            ) {
                CallbackOutcome::Returned(returned_value) => {
                    EasyPayload::convert_result_to_int(&returned_value) as usize
                }
                CallbackOutcome::Failed { is_fatal: true } => 0,
                _ => data_length,
            }
        }
        WriteMethod::IgnoreData => data_length,
        WriteMethod::ReturnBuffer => usize::MAX,
    }
}

/// php-src's `curl_read()`.
unsafe extern "C" fn read_body_callback(
    buffer_pointer: *mut c_char,
    item_size: usize,
    item_count: usize,
    payload_pointer: *mut c_void,
) -> usize {
    // SAFETY: libcurl passes the payload pointer it was given.
    let Some(easy_payload) = (unsafe { find_callback_payload(payload_pointer) }) else {
        return 0;
    };
    let wanted_length = item_size.saturating_mul(item_count);
    let Ok(easy_state) = easy_payload.easy_state.try_borrow() else {
        return 0;
    };
    let read_method = easy_state.read_handler.read_method;
    let stream_resource = easy_state.read_handler.stream_resource.clone();
    let callable_value = easy_state.read_handler.callable_value.clone();
    drop(easy_state);
    let copy_bytes = |source_bytes: &[u8]| {
        let copied_length = source_bytes.len().min(wanted_length);
        // SAFETY: libcurl's buffer holds `wanted_length` bytes.
        unsafe {
            std::ptr::copy_nonoverlapping(
                source_bytes.as_ptr(),
                buffer_pointer.cast::<u8>(),
                copied_length,
            )
        };
        copied_length
    };
    match read_method {
        ReadMethod::DirectStream => {
            let Some(php_stream) = stream_resource
                .as_ref()
                .and_then(PhpStream::find_resource_stream)
            else {
                return 0;
            };
            run_in_context(|native_context| php_stream.read_bytes(native_context, wanted_length))
                .flatten()
                .map_or(0, |read_bytes| copy_bytes(&read_bytes))
        }
        ReadMethod::UserCallback => {
            let Some(callable_value) = callable_value else {
                return 0;
            };
            let stream_value = stream_resource.map_or(PhpValue::Null, PhpValue::Resource);
            let length_value =
                PhpValue::Int(((item_size as c_int as usize).wrapping_mul(item_count)) as i64);
            match easy_payload.call_callback(
                &callable_value,
                vec![stream_value, length_value],
                true,
            ) {
                CallbackOutcome::Returned(PhpValue::String(returned_text)) => {
                    copy_bytes(returned_text.get_byte_slice())
                }
                CallbackOutcome::Returned(PhpValue::Int(returned_length)) => {
                    returned_length as usize
                }
                CallbackOutcome::Failed { is_fatal: true } => curl_sys::CURL_READFUNC_ABORT,
                _ => 0,
            }
        }
    }
}

/// php-src's `curl_progress()`.
unsafe extern "C" fn report_progress_callback(
    payload_pointer: *mut c_void,
    download_total: c_double,
    download_now: c_double,
    upload_total: c_double,
    upload_now: c_double,
) -> c_int {
    // SAFETY: libcurl passes the payload pointer it was given.
    let Some(easy_payload) = (unsafe { find_callback_payload(payload_pointer) }) else {
        return 0;
    };
    let Some(callable_value) = easy_payload
        .easy_state
        .try_borrow()
        .ok()
        .and_then(|easy_state| easy_state.progress_callable.clone())
    else {
        return 0;
    };
    let argument_items = [download_total, download_now, upload_total, upload_now]
        .into_iter()
        .map(|amount_value| PhpValue::Int(amount_value as i64))
        .collect();
    match easy_payload.call_callback(&callable_value, argument_items, true) {
        CallbackOutcome::Returned(returned_value) => {
            c_int::from(EasyPayload::convert_result_to_int(&returned_value) != 0)
        }
        CallbackOutcome::Failed { is_fatal: true } => 1,
        _ => 0,
    }
}

/// php-src's `curl_xferinfo()`.
unsafe extern "C" fn report_xferinfo_callback(
    payload_pointer: *mut c_void,
    download_total: curl_sys::curl_off_t,
    download_now: curl_sys::curl_off_t,
    upload_total: curl_sys::curl_off_t,
    upload_now: curl_sys::curl_off_t,
) -> c_int {
    // SAFETY: libcurl passes the payload pointer it was given.
    let Some(easy_payload) = (unsafe { find_callback_payload(payload_pointer) }) else {
        return 0;
    };
    let Some(callable_value) = easy_payload
        .easy_state
        .try_borrow()
        .ok()
        .and_then(|easy_state| easy_state.xferinfo_callable.clone())
    else {
        return 0;
    };
    let argument_items = vec![
        PhpValue::Int(download_total),
        PhpValue::Int(download_now),
        PhpValue::Int(upload_total),
        PhpValue::Int(upload_now),
    ];
    match easy_payload.call_callback(&callable_value, argument_items, true) {
        CallbackOutcome::Returned(returned_value) => {
            c_int::from(EasyPayload::convert_result_to_int(&returned_value) != 0)
        }
        CallbackOutcome::Failed { is_fatal: true } => 1,
        _ => 0,
    }
}

/// php-src's `curl_fnmatch()` (only FTP wildcard transfers call it, and
/// this libcurl has no FTP).
unsafe extern "C" fn match_name_callback(
    payload_pointer: *mut c_void,
    pattern_pointer: *const c_char,
    name_pointer: *const c_char,
) -> c_int {
    const FNMATCH_FAIL: c_int = 2;
    // SAFETY: libcurl passes the payload pointer it was given.
    let Some(easy_payload) = (unsafe { find_callback_payload(payload_pointer) }) else {
        return FNMATCH_FAIL;
    };
    let Some(callable_value) = easy_payload
        .easy_state
        .try_borrow()
        .ok()
        .and_then(|easy_state| easy_state.fnmatch_callable.clone())
    else {
        return FNMATCH_FAIL;
    };
    let argument_items = vec![
        make_string_value(&read_c_bytes(pattern_pointer)),
        make_string_value(&read_c_bytes(name_pointer)),
    ];
    match easy_payload.call_callback(&callable_value, argument_items, true) {
        CallbackOutcome::Returned(returned_value) => {
            EasyPayload::convert_result_to_int(&returned_value) as c_int
        }
        _ => FNMATCH_FAIL,
    }
}

/// php-src's `curl_prereqfunction()`.
unsafe extern "C" fn check_prereq_callback(
    payload_pointer: *mut c_void,
    primary_ip_pointer: *mut c_char,
    local_ip_pointer: *mut c_char,
    primary_port: c_int,
    local_port: c_int,
) -> c_int {
    const PREREQ_OK: i64 = 0;
    const PREREQ_ABORT: i64 = 1;
    const RETURN_ERROR_TEXT: &str = "The CURLOPT_PREREQFUNCTION callback must return either CURL_PREREQFUNC_OK or CURL_PREREQFUNC_ABORT";
    // SAFETY: libcurl passes the payload pointer it was given.
    let Some(easy_payload) = (unsafe { find_callback_payload(payload_pointer) }) else {
        return PREREQ_OK as c_int;
    };
    let Some(callable_value) = easy_payload
        .easy_state
        .try_borrow()
        .ok()
        .and_then(|easy_state| easy_state.prereq_callable.clone())
    else {
        return PREREQ_OK as c_int;
    };
    let argument_items = vec![
        make_string_value(&read_c_bytes(primary_ip_pointer)),
        make_string_value(&read_c_bytes(local_ip_pointer)),
        PhpValue::Int(i64::from(primary_port)),
        PhpValue::Int(i64::from(local_port)),
    ];
    match easy_payload.call_callback(&callable_value, argument_items, true) {
        CallbackOutcome::Returned(PhpValue::Int(returned_code))
            if returned_code == PREREQ_OK || returned_code == PREREQ_ABORT =>
        {
            returned_code as c_int
        }
        CallbackOutcome::Returned(PhpValue::Int(_)) => {
            run_in_context(|native_context| {
                native_context
                    .keep_pending_error(NativeError::create_value_error(RETURN_ERROR_TEXT))
            });
            PREREQ_OK as c_int
        }
        CallbackOutcome::Returned(_) => {
            run_in_context(|native_context| {
                native_context.keep_pending_error(NativeError::create_type_error(RETURN_ERROR_TEXT))
            });
            PREREQ_OK as c_int
        }
        CallbackOutcome::Failed { is_fatal: true } => PREREQ_ABORT as c_int,
        _ => PREREQ_OK as c_int,
    }
}

/// php-src's `curl_ssh_hostkeyfunction()` (only SSH calls it, and this
/// libcurl has no SSH).
unsafe extern "C" fn check_hostkey_callback(
    payload_pointer: *mut c_void,
    key_type: c_int,
    key_pointer: *const c_char,
    key_length: usize,
) -> c_int {
    const KEY_MATCH_OK: i64 = 0;
    const KEY_MISMATCH: i64 = 1;
    const RETURN_ERROR_TEXT: &str = "The CURLOPT_SSH_HOSTKEYFUNCTION callback must return either CURLKHMATCH_OK or CURLKHMATCH_MISMATCH";
    // SAFETY: libcurl passes the payload pointer it was given.
    let Some(easy_payload) = (unsafe { find_callback_payload(payload_pointer) }) else {
        return KEY_MISMATCH as c_int;
    };
    let Some(callable_value) = easy_payload
        .easy_state
        .try_borrow()
        .ok()
        .and_then(|easy_state| easy_state.hostkey_callable.clone())
    else {
        return KEY_MISMATCH as c_int;
    };
    let key_bytes = if key_pointer.is_null() {
        Vec::new()
    } else {
        // SAFETY: libcurl passes `key_length` bytes.
        unsafe { std::slice::from_raw_parts(key_pointer.cast::<u8>(), key_length) }.to_vec()
    };
    let argument_items = vec![
        PhpValue::Int(i64::from(key_type)),
        make_string_value(&key_bytes),
        PhpValue::Int(key_length as i64),
    ];
    match easy_payload.call_callback(&callable_value, argument_items, true) {
        CallbackOutcome::Returned(PhpValue::Int(returned_code))
            if returned_code == KEY_MATCH_OK || returned_code == KEY_MISMATCH =>
        {
            returned_code as c_int
        }
        CallbackOutcome::Returned(_) => {
            run_in_context(|native_context| {
                native_context.keep_pending_error(create_error(RETURN_ERROR_TEXT.to_string()))
            });
            KEY_MISMATCH as c_int
        }
        _ => KEY_MISMATCH as c_int,
    }
}

/// php-src's `curl_debug()`: keeps the request headers for
/// `CURLINFO_HEADER_OUT` and calls `CURLOPT_DEBUGFUNCTION`.
unsafe extern "C" fn report_debug_callback(
    _curl_easy: *mut CURL,
    info_type: c_int,
    data_pointer: *mut c_char,
    data_length: usize,
    payload_pointer: *mut c_void,
) -> c_int {
    // SAFETY: libcurl passes the payload pointer and `data_length` bytes.
    let (easy_payload, data_bytes) = unsafe {
        let Some(easy_payload) = find_callback_payload(payload_pointer) else {
            return 0;
        };
        let data_bytes = if data_length == 0 || data_pointer.is_null() {
            &[][..]
        } else {
            std::slice::from_raw_parts(data_pointer.cast::<u8>(), data_length)
        };
        (easy_payload, data_bytes)
    };
    let Ok(mut easy_state) = easy_payload.easy_state.try_borrow_mut() else {
        return 0;
    };
    if info_type == curl_sys::CURLINFO_HEADER_OUT {
        easy_state.header_out = Some(data_bytes.to_vec());
    }
    let Some(callable_value) = easy_state.debug_callable.clone() else {
        return 0;
    };
    drop(easy_state);
    easy_payload.call_callback(
        &callable_value,
        vec![
            PhpValue::Int(i64::from(info_type)),
            make_string_value(data_bytes),
        ],
        false,
    );
    0
}

/// The `EasyPayload` of a `CurlHandle` object.
pub(crate) fn downcast_easy_payload(
    object_payload: &Rc<dyn ObjectPayload>,
) -> Option<&EasyPayload> {
    object_payload.as_any().downcast_ref::<EasyPayload>()
}
