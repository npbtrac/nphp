//! The extensions a compiled program carries (epic 34, story 1;
//! dev-docs/10-extensions.md), as the runtime's other pieces find them:
//! their settings and constants by a name known only when the script runs.
//! Each extension's piece (`extension_runtime.rs`) answers for its own.

use crate::native_layout::{
    EXTENSION_TABLE_ADDRESS, FALSE_TAG, FLOAT_TAG, INTEGER_TAG, NULL_TAG, TEXT_TAG, TRUE_TAG,
};
use crate::value_cells::ValueCell;
use crate::value_rules::ValueView;

/// What a piece is asked for by a name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ItemAction {
    ReadSetting = 0,
    ChangeSetting = 1,
    RestoreSetting = 2,
    ReadConstant = 3,
}

/// What a piece answers.
pub const NO_ITEM: u64 = 0;
pub const ITEM_DONE: u64 = 1;
pub const ITEM_REFUSED: u64 = 2;
pub const NO_MEMORY: u64 = 3;

/// The bytes a setting is given or has (a null address for none), or a
/// constant's: its tag, and the payload of a value of another type.
#[repr(C)]
pub struct ItemRequest {
    pub value_start: *const u8,
    pub value_length: u64,
    pub value_payload: u64,
    pub value_tag: u64,
}

impl ItemRequest {
    pub fn create_request(value_bytes: &[u8]) -> ItemRequest {
        ItemRequest {
            value_start: value_bytes.as_ptr(),
            value_length: value_bytes.len() as u64,
            value_payload: 0,
            value_tag: u64::from(NULL_TAG),
        }
    }

    /// The setting's value.
    ///
    /// # Safety
    /// A piece just answered [`ItemAction::ReadSetting`]; the bytes stay
    /// until the setting changes.
    pub unsafe fn view_value(&self) -> Option<&'static [u8]> {
        // Safety: the caller's promise.
        (!self.value_start.is_null()).then(|| unsafe {
            core::slice::from_raw_parts(self.value_start, self.value_length as usize)
        })
    }
}

/// The routine of an extension's piece that finds a setting or a constant
/// by its name: the action, the name's bytes and length, the request, the
/// extension's place in the program's memory.
pub type ItemRoutine =
    unsafe extern "C" fn(u64, *const u8, u64, *mut ItemRequest, *mut u8) -> u64;

/// An extension of the program: its routine, and its place.
#[repr(C)]
#[derive(Clone, Copy)]
struct ExtensionLink {
    item_routine: ItemRoutine,
    place_address: *mut u8,
}

/// The value of a constant of an extension the program carries.
pub fn read_extension_constant(constant_name: &[u8]) -> Option<ValueView<'static>> {
    let mut item_request = ItemRequest::create_request(&[]);
    if ask_extensions(ItemAction::ReadConstant, constant_name, &mut item_request) == NO_ITEM {
        return None;
    }
    let value_payload = item_request.value_payload;
    Some(match item_request.value_tag as u8 {
        FALSE_TAG => ValueView::BooleanValue(false),
        TRUE_TAG => ValueView::BooleanValue(true),
        INTEGER_TAG => ValueView::IntegerNumber(value_payload as i64),
        FLOAT_TAG => ValueView::FloatNumber(f64::from_bits(value_payload)),
        // Safety: a piece just answered; a constant's bytes stay.
        TEXT_TAG => ValueView::TextBytes(unsafe { item_request.view_value() }.unwrap_or_default()),
        _ => ValueView::NullValue,
    })
}

/// The table nphp writes in the program's constant data; a link for each
/// extension with a setting or a constant follows it. The rest is 0 in a program none of whose
/// extensions calls the script.
#[repr(C)]
pub struct ExtensionTable {
    link_count: u64,
    /// How many functions the script has: those of the extensions have the
    /// numbers after them.
    pub script_count: u64,
    /// The program's functions, as `nphp_find_function` takes them.
    pub function_table: *const u8,
    pub switch_base: *const u8,
    /// `nphp_find_function`.
    pub find_routine: FindRoutine,
    /// `nphp_print_notices`.
    pub print_routine: unsafe extern "C" fn(*const u8, u64) -> u64,
}

/// `nphp_find_function`: the cell of a name, the functions, their switches
/// and the kind of the call; the length of a message (0 for none), and the
/// function's number.
pub type FindRoutine =
    unsafe extern "C" fn(*const ValueCell, *const u8, *const u8, u64) -> NumberPair;

/// Two numbers given back at once, in rax and rdx.
#[repr(C)]
pub struct NumberPair {
    pub first_number: u64,
    pub second_number: u64,
}

/// The program's table, for a piece of an extension: it is there.
pub fn find_extension_table() -> &'static ExtensionTable {
    // Safety: a program with a piece of an extension has the table, whose
    // address its code writes when it starts.
    unsafe { &*(*(EXTENSION_TABLE_ADDRESS as *const u64) as *const ExtensionTable) }
}

/// Asks each extension of the program in turn: what the first that has
/// the name answers, or [`NO_ITEM`].
#[cold]
#[inline(never)]
pub fn ask_extensions(
    item_action: ItemAction,
    item_name: &[u8],
    item_request: &mut ItemRequest,
) -> u64 {
    // Safety: a fixed field of the program's memory: 0, or the address of
    // the table nphp wrote in its constant data, with a link for each
    // extension after it.
    unsafe {
        let table_address = *(EXTENSION_TABLE_ADDRESS as *const u64);
        if table_address == 0 {
            return NO_ITEM;
        }
        // Read apart: the routines may be 0.
        let link_count = *(table_address as *const u64) as usize;
        let link_items = core::slice::from_raw_parts(
            (table_address + size_of::<ExtensionTable>() as u64) as *const ExtensionLink,
            link_count,
        );
        for extension_link in link_items {
            let item_answer = (extension_link.item_routine)(
                item_action as u64,
                item_name.as_ptr(),
                item_name.len() as u64,
                item_request,
                extension_link.place_address,
            );
            if item_answer != NO_ITEM {
                return item_answer;
            }
        }
    }
    NO_ITEM
}
