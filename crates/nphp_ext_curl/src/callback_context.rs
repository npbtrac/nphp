//! The engine, for libcurl's callbacks.
//!
//! libcurl calls back into nphp (to write a response, read a request
//! body, report progress, ...) from inside `curl_easy_perform()`,
//! `curl_multi_perform()` and a few other calls. php-src's callbacks reach
//! the engine through its globals; here, each built-in function that calls
//! into libcurl lends its `NativeContext` for the duration of that call
//! ([`run_with_context`]), and a callback borrows it back
//! ([`run_in_context`]). A callback that runs while no function lends one
//! (libcurl freeing a handle when its object is freed) does nothing with
//! PHP.

use std::cell::Cell;
use std::ptr::NonNull;

use nphp_ext_api::NativeContext;

type ContextPointer = NonNull<dyn NativeContext + 'static>;

thread_local! {
    static ACTIVE_CONTEXT: Cell<Option<ContextPointer>> = const { Cell::new(None) };
}

/// Runs a libcurl call with the context lent to its callbacks, and puts
/// back whatever was lent before (a callback may call another curl
/// function, which lends its own).
pub(crate) fn run_with_context<ResultType>(
    native_context: &mut dyn NativeContext,
    curl_call: impl FnOnce() -> ResultType,
) -> ResultType {
    let context_pointer = NonNull::from(native_context);
    // SAFETY: only the lifetime is erased. The pointer is taken back out
    // below, before `native_context`'s borrow ends, and the caller doesn't
    // use `native_context` while `curl_call` runs.
    let context_pointer: ContextPointer = unsafe { std::mem::transmute(context_pointer) };
    let previous_pointer =
        ACTIVE_CONTEXT.with(|active_cell| active_cell.replace(Some(context_pointer)));
    let call_result = curl_call();
    ACTIVE_CONTEXT.with(|active_cell| active_cell.set(previous_pointer));
    call_result
}

/// Runs `context_use` with the context the running curl function lent;
/// `None` when no function lent one.
pub(crate) fn run_in_context<ResultType>(
    context_use: impl FnOnce(&mut dyn NativeContext) -> ResultType,
) -> Option<ResultType> {
    let context_pointer = ACTIVE_CONTEXT.with(|active_cell| active_cell.take())?;
    // SAFETY: the pointer was lent by `run_with_context`, whose caller is
    // blocked in libcurl until this callback returns. It is taken out of
    // the cell while in use, so it is never borrowed twice; a nested
    // `run_with_context` lends its own and restores this one's absence.
    let native_context = unsafe { &mut *context_pointer.as_ptr() };
    let use_result = context_use(native_context);
    ACTIVE_CONTEXT.with(|active_cell| active_cell.set(Some(context_pointer)));
    Some(use_result)
}
