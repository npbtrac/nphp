//! `CurlShareHandle` and `CurlSharePersistentHandle`, ported from php-src's
//! `share.c`: libcurl share handles, which easy handles join with
//! `CURLOPT_SHARE` to share cookies, the DNS cache, TLS sessions, ...
//!
//! A persistent share handle lives as long as the process (php-src keeps
//! it across requests), one per set of shared data.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_int;
use std::rc::Rc;

use nphp_curl_sys as curl_sys;
use nphp_curl_sys::CURLSH;
use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, ObjectPayload, PhpArray,
    PhpString, PhpValue, make_string_value,
};

use crate::curl_constant::{
    CURL_LOCK_DATA_CONNECT, CURL_LOCK_DATA_COOKIE, CURL_LOCK_DATA_DNS, CURL_LOCK_DATA_PSL,
    CURL_LOCK_DATA_SSL_SESSION, CURLSHOPT_SHARE, CURLSHOPT_UNSHARE,
};
use crate::{create_argument_value_error, describe_value_name, read_c_bytes};

thread_local! {
    /// The persistent share handles, by the set of data they share
    /// (php-src's `CURL_G(persistent_curlsh)`). Never freed.
    static PERSISTENT_SHARE_MAP: RefCell<HashMap<u64, usize>> = RefCell::new(HashMap::new());
}

/// A share handle object's data (php-src's `php_curlsh`).
pub(crate) struct SharePayload {
    curl_share: Cell<*mut CURLSH>,
    error_number: Cell<c_int>,
    is_persistent: bool,
}

impl SharePayload {
    pub(crate) fn get_curl_share(&self) -> *mut CURLSH {
        self.curl_share.get()
    }
}

impl Drop for SharePayload {
    fn drop(&mut self) {
        let curl_share = self.curl_share.replace(std::ptr::null_mut());
        if !self.is_persistent && !curl_share.is_null() {
            // SAFETY: freed once. libcurl refuses while an easy handle
            // still uses it (an easy handle keeps its share's object).
            unsafe { curl_sys::curl_share_cleanup(curl_share) };
        }
    }
}

impl ObjectPayload for SharePayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn describe_construct_error(&self) -> Option<String> {
        Some(if self.is_persistent {
            "Cannot directly construct CurlSharePersistentHandle, use curl_share_init_persistent() instead".to_string()
        } else {
            "Cannot directly construct CurlShareHandle, use curl_share_init() instead".to_string()
        })
    }

    fn is_uncloneable(&self) -> bool {
        true
    }
}

pub(crate) fn create_unset_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(SharePayload {
        curl_share: Cell::new(std::ptr::null_mut()),
        error_number: Cell::new(0),
        is_persistent: false,
    })
}

pub(crate) fn create_unset_persistent_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(SharePayload {
        curl_share: Cell::new(std::ptr::null_mut()),
        error_number: Cell::new(0),
        is_persistent: true,
    })
}

fn run_with_share_argument(
    native_context: &mut dyn NativeContext,
    share_use: impl FnOnce(&mut dyn NativeContext, &SharePayload) -> NativeResult,
) -> NativeResult {
    let PhpValue::Object(share_object) = native_context.read_argument(0).resolve_reference() else {
        return Ok(PhpValue::Null);
    };
    let Some(object_payload) = share_object.get_native_payload() else {
        return Ok(PhpValue::Null);
    };
    let Some(share_payload) = object_payload.as_any().downcast_ref::<SharePayload>() else {
        return Ok(PhpValue::Null);
    };
    share_use(native_context, share_payload)
}

/// `curl_share_init()`.
pub(crate) fn run_curl_share_init(native_context: &mut dyn NativeContext) -> NativeResult {
    curl_sys::ensure_global_init();
    let share_object = native_context.create_bare_object("CurlShareHandle")?;
    share_object.set_native_payload(Rc::new(SharePayload {
        // SAFETY: plain libcurl call.
        curl_share: Cell::new(unsafe { curl_sys::curl_share_init() }),
        error_number: Cell::new(0),
        is_persistent: false,
    }));
    Ok(PhpValue::Object(share_object))
}

/// `curl_share_close()`: nothing since PHP 8.0.
pub(crate) fn run_curl_share_close(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Null)
}

/// `curl_share_setopt()`.
pub(crate) fn run_curl_share_setopt(native_context: &mut dyn NativeContext) -> NativeResult {
    let share_option = native_context.read_int_argument(1);
    let option_value = native_context.read_argument(2).resolve_reference();
    run_with_share_argument(native_context, |native_context, share_payload| {
        let share_error = match share_option {
            CURLSHOPT_SHARE | CURLSHOPT_UNSHARE => {
                let lock_data = native_context.convert_to_int(&option_value);
                // SAFETY: the share handle is alive; the option takes an int.
                unsafe {
                    curl_sys::curl_share_setopt(
                        share_payload.get_curl_share(),
                        share_option as c_int,
                        lock_data as c_int,
                    )
                }
            }
            _ => {
                share_payload.error_number.set(curl_sys::CURLSHE_BAD_OPTION);
                return Err(create_argument_value_error(
                    native_context,
                    2,
                    "option",
                    "is not a valid cURL share option",
                ));
            }
        };
        share_payload.error_number.set(share_error);
        Ok(PhpValue::Bool(share_error == curl_sys::CURLSHE_OK))
    })
}

/// `curl_share_errno()`.
pub(crate) fn run_curl_share_errno(native_context: &mut dyn NativeContext) -> NativeResult {
    run_with_share_argument(native_context, |_, share_payload| {
        Ok(PhpValue::Int(i64::from(share_payload.error_number.get())))
    })
}

/// `curl_share_strerror()`.
pub(crate) fn run_curl_share_strerror(native_context: &mut dyn NativeContext) -> NativeResult {
    let error_code = native_context.read_int_argument(0);
    // SAFETY: curl_share_strerror() returns a static string.
    let text_pointer = unsafe { curl_sys::curl_share_strerror(error_code as c_int) };
    if text_pointer.is_null() {
        return Ok(PhpValue::Null);
    }
    Ok(make_string_value(&read_c_bytes(text_pointer)))
}

/// php-src's `zval_try_get_long()`: `None` for a value that isn't an int.
fn try_read_long(php_value: &PhpValue) -> Option<i64> {
    match php_value {
        PhpValue::Int(int_value) => Some(*int_value),
        PhpValue::Bool(bool_value) => Some(i64::from(*bool_value)),
        PhpValue::Null => Some(0),
        PhpValue::Float(float_value)
            if float_value.is_finite()
                && *float_value >= i64::MIN as f64
                && *float_value < i64::MAX as f64 =>
        {
            Some(*float_value as i64)
        }
        PhpValue::String(string_value) => {
            let text_value = std::str::from_utf8(string_value.get_byte_slice()).ok()?;
            let trimmed_text =
                text_value.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
            let trimmed_text =
                trimmed_text.trim_end_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
            trimmed_text.parse::<i64>().ok().or_else(|| {
                trimmed_text
                    .parse::<f64>()
                    .ok()
                    .filter(|float_value| float_value.is_finite())
                    .map(|float_value| float_value as i64)
            })
        }
        _ => None,
    }
}

/// `curl_share_init_persistent()`.
pub(crate) fn run_curl_share_init_persistent(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let option_array = native_context.read_array_argument(0);
    if option_array.get_length() == 0 {
        return Err(create_argument_value_error(
            native_context,
            1,
            "share_options",
            "must not be empty",
        ));
    }
    let mut persistent_id: u64 = 0;
    for (_, entry_value) in option_array.iterate_entry_items() {
        let entry_value = entry_value.resolve_reference();
        let Some(lock_data) = try_read_long(&entry_value) else {
            return Err(native_context.create_argument_error(
                "TypeError",
                1,
                "share_options",
                &format!(
                    "must contain only int values, {} given",
                    describe_value_name(&entry_value)
                ),
            ));
        };
        persistent_id |= match lock_data {
            CURL_LOCK_DATA_COOKIE => {
                return Err(create_argument_value_error(
                    native_context,
                    1,
                    "share_options",
                    "must not contain CURL_LOCK_DATA_COOKIE because sharing cookies across PHP requests is unsafe",
                ));
            }
            CURL_LOCK_DATA_DNS => 1 << 0,
            CURL_LOCK_DATA_SSL_SESSION => 1 << 1,
            CURL_LOCK_DATA_CONNECT => 1 << 2,
            CURL_LOCK_DATA_PSL => 1 << 3,
            _ => {
                return Err(create_argument_value_error(
                    native_context,
                    1,
                    "share_options",
                    "must contain only CURL_LOCK_DATA_* constants",
                ));
            }
        };
    }
    curl_sys::ensure_global_init();
    let share_object = native_context.create_bare_object("CurlSharePersistentHandle")?;
    let mut shared_array = PhpArray::create_empty();
    let lock_data_items = [
        CURL_LOCK_DATA_DNS,
        CURL_LOCK_DATA_SSL_SESSION,
        CURL_LOCK_DATA_CONNECT,
        CURL_LOCK_DATA_PSL,
    ];
    for (bit_index, lock_data) in lock_data_items.into_iter().enumerate() {
        if persistent_id & (1 << bit_index) != 0 {
            let _ = shared_array.push_value(PhpValue::Int(lock_data));
        }
    }
    share_object.write_property(PhpString::from("options"), PhpValue::Array(shared_array));
    let existing_share =
        PERSISTENT_SHARE_MAP.with(|share_map| share_map.borrow().get(&persistent_id).copied());
    let curl_share = match existing_share {
        Some(share_address) => share_address as *mut CURLSH,
        None => {
            // SAFETY: a new share handle, set up and then kept for good.
            let curl_share = unsafe { curl_sys::curl_share_init() };
            for (bit_index, lock_data) in lock_data_items.into_iter().enumerate() {
                if persistent_id & (1 << bit_index) == 0 {
                    continue;
                }
                // SAFETY: as above.
                let share_error = unsafe {
                    curl_sys::curl_share_setopt(
                        curl_share,
                        curl_sys::CURLSHOPT_SHARE,
                        lock_data as c_int,
                    )
                };
                if share_error != curl_sys::CURLSHE_OK {
                    // SAFETY: never handed out.
                    let error_text =
                        read_c_bytes(unsafe { curl_sys::curl_share_strerror(share_error) });
                    unsafe { curl_sys::curl_share_cleanup(curl_share) };
                    return Err(NativeError::create_throw(
                        "Exception",
                        format!(
                            "Could not construct persistent cURL share handle: {}",
                            String::from_utf8_lossy(&error_text)
                        ),
                    ));
                }
            }
            PERSISTENT_SHARE_MAP.with(|share_map| {
                share_map
                    .borrow_mut()
                    .insert(persistent_id, curl_share as usize)
            });
            curl_share
        }
    };
    share_object.set_native_payload(Rc::new(SharePayload {
        curl_share: Cell::new(curl_share),
        error_number: Cell::new(0),
        is_persistent: true,
    }));
    Ok(PhpValue::Object(share_object))
}
