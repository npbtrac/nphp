//! `CurlMultiHandle` and the multi interface, ported from php-src's
//! `multi.c`: several transfers run at once, driven by
//! `curl_multi_exec()` and `curl_multi_select()`. The multi handle keeps
//! the `CurlHandle` objects added to it, so their easy handles (and the
//! payloads libcurl's callbacks use) live as long as libcurl may use them.

use std::cell::{Cell, RefCell};
use std::ffi::{c_int, c_long, c_void};
use std::rc::Rc;

use nphp_curl_sys as curl_sys;
use nphp_curl_sys::{CURL, CURLM};
use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, ObjectHandle, ObjectPayload,
    PhpArray, PhpValue, make_string_value,
};

use crate::callback_context::run_with_context;
use crate::curl_constant::*;
use crate::easy_handle::{
    EasyPayload, WriteMethod, cleanup_last_transfer, downcast_easy_payload, rebuild_pending_post,
    verify_handlers,
};
use crate::{create_argument_value_error, create_error, describe_callable_problem, read_c_bytes};

/// A `CurlMultiHandle` object's data (php-src's `php_curlm`).
pub(crate) struct MultiPayload {
    curl_multi: Cell<*mut CURLM>,
    /// The `CurlHandle` objects added, in order (php-src's `easyh`).
    easy_object_items: RefCell<Vec<ObjectHandle>>,
    push_callable: RefCell<Option<PhpValue>>,
    error_number: Cell<c_int>,
}

impl Drop for MultiPayload {
    fn drop(&mut self) {
        let curl_multi = self.curl_multi.replace(std::ptr::null_mut());
        if !curl_multi.is_null() {
            // SAFETY: freed once; the easy handles are still alive (their
            // objects are dropped after this).
            unsafe { curl_sys::curl_multi_cleanup(curl_multi) };
        }
        for easy_object in self.easy_object_items.get_mut().drain(..) {
            mark_multi_member(&easy_object, false);
        }
    }
}

/// Counts a `CurlHandle` in or out of a multi handle.
fn mark_multi_member(easy_object: &ObjectHandle, is_added: bool) {
    run_with_easy_object(easy_object, |easy_payload| {
        easy_payload.change_multi_count(is_added)
    });
}

impl ObjectPayload for MultiPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        let mut owned_items: Vec<PhpValue> = match self.easy_object_items.try_borrow_mut() {
            Ok(mut easy_object_items) => {
                easy_object_items.drain(..).map(PhpValue::Object).collect()
            }
            Err(_) => Vec::new(),
        };
        if let Ok(mut push_callable) = self.push_callable.try_borrow_mut()
            && let Some(callable_value) = push_callable.take()
        {
            owned_items.push(callable_value);
        }
        owned_items
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn describe_construct_error(&self) -> Option<String> {
        Some("Cannot directly construct CurlMultiHandle, use curl_multi_init() instead".to_string())
    }

    fn is_uncloneable(&self) -> bool {
        true
    }

    fn is_int_cast_to_id(&self) -> bool {
        true
    }
}

pub(crate) fn create_unset_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(MultiPayload {
        curl_multi: Cell::new(std::ptr::null_mut()),
        easy_object_items: RefCell::new(Vec::new()),
        push_callable: RefCell::new(None),
        error_number: Cell::new(0),
    })
}

fn run_with_multi_argument(
    native_context: &mut dyn NativeContext,
    multi_use: impl FnOnce(&mut dyn NativeContext, &MultiPayload) -> NativeResult,
) -> NativeResult {
    let PhpValue::Object(multi_object) = native_context.read_argument(0).resolve_reference() else {
        return Ok(PhpValue::Null);
    };
    let Some(object_payload) = multi_object.get_native_payload() else {
        return Ok(PhpValue::Null);
    };
    let Some(multi_payload) = object_payload.as_any().downcast_ref::<MultiPayload>() else {
        return Ok(PhpValue::Null);
    };
    if multi_payload.curl_multi.get().is_null() {
        return Err(create_error(
            "CurlMultiHandle object is not initialized".to_string(),
        ));
    }
    multi_use(native_context, multi_payload)
}

/// Runs `easy_use` with the payload of a `CurlHandle` object.
fn run_with_easy_object<ResultType>(
    easy_object: &ObjectHandle,
    easy_use: impl FnOnce(&EasyPayload) -> ResultType,
) -> Option<ResultType> {
    let object_payload = easy_object.get_native_payload()?;
    let easy_payload = downcast_easy_payload(&object_payload)?;
    Some(easy_use(easy_payload))
}

/// `curl_multi_init()`.
pub(crate) fn run_curl_multi_init(native_context: &mut dyn NativeContext) -> NativeResult {
    curl_sys::ensure_global_init();
    // SAFETY: plain libcurl call.
    let curl_multi = unsafe { curl_sys::curl_multi_init() };
    if curl_multi.is_null() {
        return Err(create_error(format!(
            "{}(): Could not initialize a new cURL multi handle",
            native_context.get_function_name()
        )));
    }
    let multi_object = match native_context.create_bare_object("CurlMultiHandle") {
        Ok(multi_object) => multi_object,
        Err(native_error) => {
            // SAFETY: never handed out.
            unsafe { curl_sys::curl_multi_cleanup(curl_multi) };
            return Err(native_error);
        }
    };
    multi_object.set_native_payload(Rc::new(MultiPayload {
        curl_multi: Cell::new(curl_multi),
        easy_object_items: RefCell::new(Vec::new()),
        push_callable: RefCell::new(None),
        error_number: Cell::new(0),
    }));
    Ok(PhpValue::Object(multi_object))
}

/// The `CurlHandle` object of argument 1.
fn read_easy_argument(native_context: &dyn NativeContext) -> Option<ObjectHandle> {
    match native_context.read_argument(1).resolve_reference() {
        PhpValue::Object(easy_object) => Some(easy_object),
        _ => None,
    }
}

/// `curl_multi_add_handle()`.
pub(crate) fn run_curl_multi_add_handle(native_context: &mut dyn NativeContext) -> NativeResult {
    let Some(easy_object) = read_easy_argument(native_context) else {
        return Ok(PhpValue::Null);
    };
    run_with_multi_argument(native_context, |native_context, multi_payload| {
        let Some(easy_result) = run_with_easy_object(&easy_object, |easy_payload| {
            rebuild_pending_post(native_context, easy_payload)?;
            verify_handlers(native_context, easy_payload, true);
            cleanup_last_transfer(easy_payload);
            Ok::<_, NativeError>(easy_payload.get_curl_easy())
        }) else {
            return Ok(PhpValue::Null);
        };
        let curl_easy = easy_result?;
        if curl_easy.is_null() {
            return Err(create_error(
                "CurlHandle object is not initialized".to_string(),
            ));
        }
        let curl_multi = multi_payload.curl_multi.get();
        // SAFETY: both handles are alive.
        let multi_error = run_with_context(native_context, || unsafe {
            curl_sys::curl_multi_add_handle(curl_multi, curl_easy)
        });
        multi_payload.error_number.set(multi_error);
        if multi_error == curl_sys::CURLM_OK {
            mark_multi_member(&easy_object, true);
            multi_payload
                .easy_object_items
                .borrow_mut()
                .push(easy_object.clone());
        }
        Ok(PhpValue::Int(i64::from(multi_error)))
    })
}

/// `curl_multi_remove_handle()`.
pub(crate) fn run_curl_multi_remove_handle(native_context: &mut dyn NativeContext) -> NativeResult {
    let Some(easy_object) = read_easy_argument(native_context) else {
        return Ok(PhpValue::Null);
    };
    run_with_multi_argument(native_context, |native_context, multi_payload| {
        let curl_easy = run_with_easy_object(&easy_object, EasyPayload::get_curl_easy)
            .unwrap_or(std::ptr::null_mut());
        let curl_multi = multi_payload.curl_multi.get();
        // SAFETY: the multi handle is alive; libcurl checks the easy one.
        let multi_error = run_with_context(native_context, || unsafe {
            curl_sys::curl_multi_remove_handle(curl_multi, curl_easy)
        });
        multi_payload.error_number.set(multi_error);
        if multi_error == curl_sys::CURLM_OK {
            let removed_object = {
                let mut easy_object_items = multi_payload.easy_object_items.borrow_mut();
                easy_object_items
                    .iter()
                    .position(|listed_object| listed_object.is_same_object(&easy_object))
                    .map(|listed_index| easy_object_items.remove(listed_index))
            };
            if let Some(removed_object) = removed_object {
                mark_multi_member(&removed_object, false);
            }
        }
        Ok(PhpValue::Int(i64::from(multi_error)))
    })
}

/// `curl_multi_get_handles()`.
pub(crate) fn run_curl_multi_get_handles(native_context: &mut dyn NativeContext) -> NativeResult {
    run_with_multi_argument(native_context, |_, multi_payload| {
        let handle_items = multi_payload
            .easy_object_items
            .borrow()
            .iter()
            .cloned()
            .map(PhpValue::Object)
            .collect();
        Ok(PhpValue::Array(PhpArray::create_list(handle_items)))
    })
}

/// `curl_multi_select()`.
pub(crate) fn run_curl_multi_select(native_context: &mut dyn NativeContext) -> NativeResult {
    let wait_timeout = native_context.read_float_argument(1);
    run_with_multi_argument(native_context, |native_context, multi_payload| {
        let timeout_limit = f64::from(i32::MAX) / 1000.0;
        if !(wait_timeout >= 0.0 && wait_timeout <= timeout_limit) {
            return Err(create_argument_value_error(
                native_context,
                2,
                "timeout",
                &format!("must be between 0 and {timeout_limit:.6}"),
            ));
        }
        let curl_multi = multi_payload.curl_multi.get();
        let mut ready_count: c_int = 0;
        // SAFETY: the multi handle is alive.
        let multi_error = run_with_context(native_context, || unsafe {
            curl_sys::curl_multi_wait(
                curl_multi,
                std::ptr::null_mut(),
                0,
                (wait_timeout * 1000.0) as c_int,
                &mut ready_count,
            )
        });
        if multi_error != curl_sys::CURLM_OK {
            multi_payload.error_number.set(multi_error);
            return Ok(PhpValue::Int(-1));
        }
        Ok(PhpValue::Int(i64::from(ready_count)))
    })
}

/// `curl_multi_exec()`.
pub(crate) fn run_curl_multi_exec(native_context: &mut dyn NativeContext) -> NativeResult {
    let running_value = native_context.read_argument(1).resolve_reference();
    run_with_multi_argument(native_context, |native_context, multi_payload| {
        let easy_object_items = multi_payload.easy_object_items.borrow().clone();
        for easy_object in &easy_object_items {
            run_with_easy_object(easy_object, |easy_payload| {
                verify_handlers(native_context, easy_payload, true)
            });
        }
        let mut running_count = native_context.convert_to_int(&running_value) as c_int;
        let curl_multi = multi_payload.curl_multi.get();
        native_context.flush_standard_output();
        // SAFETY: the multi handle is alive, and so are its easy handles
        // (the objects are kept in the list, and in `easy_object_items`).
        let multi_error = run_with_context(native_context, || unsafe {
            curl_sys::curl_multi_perform(curl_multi, &mut running_count)
        });
        drop(easy_object_items);
        native_context.write_reference_argument(1, PhpValue::Int(i64::from(running_count)));
        multi_payload.error_number.set(multi_error);
        Ok(PhpValue::Int(i64::from(multi_error)))
    })
}

/// `curl_multi_getcontent()`.
pub(crate) fn run_curl_multi_getcontent(native_context: &mut dyn NativeContext) -> NativeResult {
    let PhpValue::Object(easy_object) = native_context.read_argument(0).resolve_reference() else {
        return Ok(PhpValue::Null);
    };
    Ok(run_with_easy_object(&easy_object, |easy_payload| {
        let easy_state = easy_payload.easy_state.borrow();
        if easy_state.write_handler.write_method == WriteMethod::ReturnBuffer {
            make_string_value(&easy_state.write_handler.buffer_bytes)
        } else {
            PhpValue::Null
        }
    })
    .unwrap_or(PhpValue::Null))
}

/// `curl_multi_info_read()`.
pub(crate) fn run_curl_multi_info_read(native_context: &mut dyn NativeContext) -> NativeResult {
    let wants_queue_count = native_context.is_argument_passed(1);
    run_with_multi_argument(native_context, |native_context, multi_payload| {
        let mut queued_count: c_int = 0;
        // SAFETY: the multi handle is alive; the message stays valid until
        // the next call into the multi handle.
        let (message_kind, easy_pointer, transfer_result) = unsafe {
            let message_pointer =
                curl_sys::curl_multi_info_read(multi_payload.curl_multi.get(), &mut queued_count);
            if message_pointer.is_null() {
                return Ok(PhpValue::Bool(false));
            }
            (
                (*message_pointer).msg,
                (*message_pointer).easy_handle,
                (*message_pointer).data.result,
            )
        };
        if wants_queue_count {
            native_context.write_reference_argument(1, PhpValue::Int(i64::from(queued_count)));
        }
        let mut result_array = PhpArray::create_empty();
        result_array.set_value("msg".into(), PhpValue::Int(i64::from(message_kind)));
        result_array.set_value("result".into(), PhpValue::Int(i64::from(transfer_result)));
        if let Some(easy_object) = find_easy_object(multi_payload, easy_pointer) {
            run_with_easy_object(&easy_object, |easy_payload| {
                easy_payload.set_error_number(transfer_result)
            });
            result_array.set_value("handle".into(), PhpValue::Object(easy_object));
        }
        Ok(PhpValue::Array(result_array))
    })
}

/// php-src's `_php_curl_multi_find_easy_handle()`.
fn find_easy_object(multi_payload: &MultiPayload, easy_pointer: *mut CURL) -> Option<ObjectHandle> {
    multi_payload
        .easy_object_items
        .borrow()
        .iter()
        .find(|easy_object| {
            run_with_easy_object(easy_object, |easy_payload| {
                easy_payload.get_curl_easy() == easy_pointer
            })
            .unwrap_or(false)
        })
        .cloned()
}

/// `curl_multi_close()`: removes every handle.
pub(crate) fn run_curl_multi_close(native_context: &mut dyn NativeContext) -> NativeResult {
    run_with_multi_argument(native_context, |native_context, multi_payload| {
        let easy_object_items = std::mem::take(&mut *multi_payload.easy_object_items.borrow_mut());
        let curl_multi = multi_payload.curl_multi.get();
        for easy_object in &easy_object_items {
            run_with_easy_object(easy_object, |easy_payload| {
                verify_handlers(native_context, easy_payload, true);
                let curl_easy = easy_payload.get_curl_easy();
                // SAFETY: both handles are alive.
                let multi_error = run_with_context(native_context, || unsafe {
                    curl_sys::curl_multi_remove_handle(curl_multi, curl_easy)
                });
                if multi_error == curl_sys::CURLM_OK {
                    easy_payload.change_multi_count(false);
                }
            });
        }
        drop(easy_object_items);
        Ok(PhpValue::Null)
    })
}

/// `curl_multi_errno()`.
pub(crate) fn run_curl_multi_errno(native_context: &mut dyn NativeContext) -> NativeResult {
    run_with_multi_argument(native_context, |_, multi_payload| {
        Ok(PhpValue::Int(i64::from(multi_payload.error_number.get())))
    })
}

/// `curl_multi_strerror()`.
pub(crate) fn run_curl_multi_strerror(native_context: &mut dyn NativeContext) -> NativeResult {
    let error_code = native_context.read_int_argument(0);
    // SAFETY: curl_multi_strerror() returns a static string.
    let text_pointer = unsafe { curl_sys::curl_multi_strerror(error_code as c_int) };
    if text_pointer.is_null() {
        return Ok(PhpValue::Null);
    }
    Ok(make_string_value(&read_c_bytes(text_pointer)))
}

/// `curl_multi_setopt()`.
pub(crate) fn run_curl_multi_setopt(native_context: &mut dyn NativeContext) -> NativeResult {
    let multi_option = native_context.read_int_argument(1);
    let option_value = native_context.read_argument(2).resolve_reference();
    run_with_multi_argument(native_context, |native_context, multi_payload| {
        let curl_multi = multi_payload.curl_multi.get();
        let multi_error = match multi_option {
            CURLMOPT_PIPELINING
            | CURLMOPT_MAXCONNECTS
            | CURLMOPT_CHUNK_LENGTH_PENALTY_SIZE
            | CURLMOPT_CONTENT_LENGTH_PENALTY_SIZE
            | CURLMOPT_MAX_HOST_CONNECTIONS
            | CURLMOPT_MAX_PIPELINE_LENGTH
            | CURLMOPT_MAX_TOTAL_CONNECTIONS
            | CURLMOPT_MAX_CONCURRENT_STREAMS => {
                let long_value = native_context.convert_to_int(&option_value);
                if multi_option == CURLMOPT_PIPELINING && long_value & 1 != 0 {
                    native_context.report_warning("CURLPIPE_HTTP1 is no longer supported");
                }
                // SAFETY: the multi handle is alive; these take a long (or
                // a curl_off_t, the same size).
                unsafe {
                    curl_sys::curl_multi_setopt(
                        curl_multi,
                        multi_option as c_int,
                        long_value as c_long,
                    )
                }
            }
            CURLMOPT_PUSHFUNCTION => {
                *multi_payload.push_callable.borrow_mut() = None;
                if !native_context.check_callable(&option_value) {
                    let problem_text = describe_callable_problem(native_context, &option_value);
                    return Err(native_context.create_argument_error(
                        "TypeError",
                        2,
                        "option",
                        &format!(
                            "must be a valid callback for option CURLMOPT_PUSHFUNCTION, {problem_text}"
                        ),
                    ));
                }
                *multi_payload.push_callable.borrow_mut() = Some(option_value.clone());
                // SAFETY: the multi handle is alive; the payload outlives it.
                unsafe {
                    let push_error = curl_sys::curl_multi_setopt(
                        curl_multi,
                        curl_sys::CURLMOPT_PUSHFUNCTION,
                        deny_server_push as curl_sys::curl_push_callback,
                    );
                    if push_error != curl_sys::CURLM_OK {
                        return Ok(PhpValue::Bool(false));
                    }
                    curl_sys::curl_multi_setopt(
                        curl_multi,
                        curl_sys::CURLMOPT_PUSHDATA,
                        (multi_payload as *const MultiPayload).cast::<c_void>(),
                    )
                }
            }
            _ => {
                multi_payload
                    .error_number
                    .set(curl_sys::CURLM_UNKNOWN_OPTION);
                return Err(create_argument_value_error(
                    native_context,
                    2,
                    "option",
                    "is not a valid cURL multi option",
                ));
            }
        };
        multi_payload.error_number.set(multi_error);
        Ok(PhpValue::Bool(multi_error == curl_sys::CURLM_OK))
    })
}

/// The server push callback. Pushes come only over HTTP/2, which this
/// libcurl doesn't have (no nghttp2), so libcurl never calls it; a push
/// would be refused.
unsafe extern "C" fn deny_server_push(
    _parent_easy: *mut CURL,
    _pushed_easy: *mut CURL,
    _header_count: usize,
    _push_headers: *mut curl_sys::curl_pushheaders,
    _payload_pointer: *mut c_void,
) -> c_int {
    curl_sys::CURL_PUSH_DENY
}
