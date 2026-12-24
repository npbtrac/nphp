//! What nphp gives this crate and calls in it. Both modes have these
//! routines (`crates/nphp/src/extension_calls.rs`), found when nphp or a
//! piece of its runtime is linked, so that a call of one is a direct one
//! the compiler can write in place.

use core::fmt::Arguments;
use core::mem::MaybeUninit;
use core::ptr::NonNull;

use crate::argument_values::{ArgumentValue, ArrayKey};
use crate::function_call::{LoadedExtension, MessageLevel, StopKind};

/// One of nphp's own values: 16 bytes nobody here reads.
#[repr(C, align(8))]
pub struct RawValue(pub MaybeUninit<u64>, pub MaybeUninit<u64>);

/// The call nphp runs, of which only nphp knows more.
pub type CallHost = NonNull<()>;

/// Writes the bytes of a new string, and gives how many it wrote.
pub type FillBytes<'fill> = &'fill mut dyn FnMut(&mut [u8]) -> usize;

/// Lets go of what the state at an address holds.
pub type DropState = unsafe fn(NonNull<u8>);

/// A key and a value of an array, and the place they are at.
pub type FoundPlace<'array> = (usize, ArrayKey<'array>, ArgumentValue<'array>);

/// What a function of the script gave, or the number of why it stopped.
pub type ScriptResult = Result<RawValue, u64>;

macro_rules! declare_routines {
    ($($(#[$routine_note:meta])* $routine_name:ident: fn($($parameter_name:ident: $parameter_type:ty),*) $(-> $given_type:ty)?;)*) => {
        /// The routines, as nphp's side and this one must agree on them:
        /// each builds one of these from its own.
        pub struct EngineRoutines {
            $($(#[$routine_note])* pub $routine_name: unsafe fn($($parameter_type),*) $(-> $given_type)?,)*
        }

        unsafe extern "Rust" {
            $($(#[$routine_note])* pub fn $routine_name($($parameter_name: $parameter_type),*) $(-> $given_type)?;)*
        }

        const _: fn() -> EngineRoutines = || EngineRoutines { $($routine_name,)* };
    };
}

declare_routines! {
    /// Looks at a value.
    nphp_host_view_value: fn(raw_value: &RawValue) -> ArgumentValue<'_>;
    /// One more use of a value.
    nphp_host_share_value: fn(raw_value: &RawValue) -> RawValue;
    /// The end of one use of a value.
    nphp_host_release_value: fn(raw_value: &mut RawValue);
    /// How many elements an array has.
    nphp_host_count_items: fn(block_address: u64) -> usize;
    /// Whether an array is a list.
    nphp_host_check_list: fn(block_address: u64) -> bool;
    /// The value of a key.
    nphp_host_find_item: fn(block_address: u64, array_key: ArrayKey<'_>) -> Option<ArgumentValue<'static>>;
    /// The first element at a place or after it.
    nphp_host_read_place: fn(block_address: u64, first_place: usize) -> Option<FoundPlace<'static>>;
    /// A value from a plain one.
    nphp_host_create_plain: fn(plain_value: ArgumentValue<'_>) -> RawValue;
    /// A string of at most this many bytes; `None` past the memory limit.
    nphp_host_create_text: fn(most_length: usize, fill_bytes: FillBytes<'_>) -> Option<RawValue>;
    /// Adds bytes to a string: `false`, with the string as it was, past
    /// the memory limit.
    nphp_host_append_text: fn(raw_text: &mut RawValue, added_bytes: &[u8]) -> bool;
    /// An array with room for this many elements; `None` past the limit.
    nphp_host_create_array: fn(room_count: usize) -> Option<RawValue>;
    /// Gives a key of an array a value, or adds one after its last key:
    /// `false` past the memory limit, or past the last key there is.
    nphp_host_set_item: fn(raw_array: &mut RawValue, array_key: Option<ArrayKey<'_>>, raw_item: RawValue) -> bool;
    /// How many values the call gave.
    nphp_host_count_given: fn(call_host: CallHost) -> usize;
    /// The values of `...$values`, which stay while the call runs.
    nphp_host_read_rest: fn(call_host: CallHost) -> &'static [&'static RawValue];
    /// One more use of a value the call gave.
    nphp_host_share_argument: fn(call_host: CallHost, argument_index: usize) -> RawValue;
    /// Keeps a message for the script's output; with the function's name
    /// before it, or not.
    nphp_host_keep_message: fn(call_host: CallHost, message_level: MessageLevel, has_name: bool, message_text: Arguments<'_>);
    /// Keeps the error the script stops with: about a value of the call,
    /// by its index, or as it is.
    nphp_host_stop_call: fn(call_host: CallHost, stop_kind: StopKind, argument_index: Option<usize>, message_text: Arguments<'_>) -> u64;
    /// Keeps that there is no memory for what the function makes.
    nphp_host_stop_memory: fn(call_host: CallHost) -> u64;
    /// The memory of what the extension keeps for the request, and
    /// whether it is new; `None` past the memory limit. `drop_state` lets
    /// go of what it holds when the request ends.
    nphp_host_open_state: fn(call_host: CallHost, state_size: usize, drop_state: DropState) -> Option<(NonNull<u8>, bool)>;
    /// The value of a setting.
    nphp_host_read_setting: fn(call_host: CallHost, setting_index: usize) -> Option<&'static [u8]>;
    /// Calls the function of the script a value of the call names.
    nphp_host_call_function: fn(call_host: CallHost, argument_index: usize, argument_values: &mut [RawValue]) -> ScriptResult;
    /// The extensions nphp has.
    nphp_host_list_extensions: fn(call_host: CallHost) -> &'static [LoadedExtension];
}
