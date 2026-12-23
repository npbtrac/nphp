//! A call whose last values have names, as the compiled code keeps it
//! on its stack while its function runs, and how a stack trace shows the
//! one `call_user_func` makes: read both by the routines that make such a
//! call (`named_arguments.rs`) and by the errors' reports
//! (`stop_reports.rs`).

use core::fmt::Write;

use crate::php_messages::write_named_frame;
use crate::value_cells::{ValueCell, view_cell};

/// How many values of a call with names, in the order of the parameters,
/// need no block of their own.
pub(crate) const PLACE_CELL_COUNT: usize = 8;

/// A call whose last values have names, as the compiled code keeps it on
/// its stack while the function runs.
#[repr(C)]
pub struct NamedState {
    /// The function's number, the first of the call's values (those with
    /// no name come first) and how many; then those of the function that
    /// is called: a call as `nphp_resolve_call` takes one.
    pub(crate) function_number: i64,
    pub(crate) argument_cells: u64,
    pub(crate) argument_count: u64,
    /// The block of the values in the order of the parameters, when they
    /// don't fit in `place_cells`; else 0.
    pub(crate) place_block: u64,
    /// For `call_user_func`, whose call a stack trace shows too: the
    /// first of its values, and the names; 0 for any other function.
    pub(crate) user_cells: u64,
    pub(crate) user_names: u64,
    /// 1 when a value left out stops the call, which PHP finds at the line
    /// of its last value.
    pub(crate) fails_last: u64,
    pub(crate) state_padding: u64,
    /// The values in the order of the parameters, when they fit.
    pub(crate) place_cells: [ValueCell; PLACE_CELL_COUNT],
}

const _: () = assert!(core::mem::size_of::<NamedState>() == 192);

impl NamedState {
    /// Whether `call_user_func` makes the call.
    pub(crate) fn is_user_call(&self) -> bool {
        self.user_cells != 0
    }
}

/// The names of a call's last values, in the constant data: how many
/// values come before them, how many names, then for each where its bytes
/// are from the list's start and their length; then the bytes.
#[derive(Clone, Copy)]
pub(crate) struct NameList {
    pub(crate) list_start: *const u8,
}

impl NameList {
    fn read_number(self, number_index: usize) -> u32 {
        // Safety: the list nphp wrote is as long as its own counts say.
        unsafe { (self.list_start.add(4 * number_index) as *const u32).read_unaligned() }
    }

    pub(crate) fn count_positional(self) -> usize {
        self.read_number(0) as usize
    }

    pub(crate) fn count_names(self) -> usize {
        self.read_number(1) as usize
    }

    pub(crate) fn find_name(self, name_index: usize) -> &'static [u8] {
        let name_offset = self.read_number(2 + 2 * name_index) as usize;
        let name_length = self.read_number(3 + 2 * name_index) as usize;
        // Safety: the list nphp wrote has the name's bytes there.
        unsafe { core::slice::from_raw_parts(self.list_start.add(name_offset), name_length) }
    }

    pub(crate) fn list_names(self) -> impl Iterator<Item = &'static [u8]> {
        (0..self.count_names()).map(move |name_index| self.find_name(name_index))
    }
}

/// What is left to give of a call whose last values have names.
pub(crate) struct LeftValues {
    /// Those with no name.
    pub(crate) positional_cells: *const ValueCell,
    pub(crate) positional_count: usize,
    /// Those with one, and the name taken as `call_user_func`'s own.
    pub(crate) named_cells: *const ValueCell,
    pub(crate) name_list: NameList,
    pub(crate) taken_name: Option<usize>,
}

impl LeftValues {
    /// The names still to give, by their places in the list.
    pub(crate) fn list_name_indexes(&self) -> impl Iterator<Item = usize> + use<> {
        let taken_name = self.taken_name;
        (0..self.name_list.count_names()).filter(move |&name_index| Some(name_index) != taken_name)
    }

    /// The name of the function `call_user_func` calls.
    pub(crate) fn find_callback_cell(&self) -> Option<*const ValueCell> {
        if self.positional_count > 0 {
            return Some(self.positional_cells);
        }
        // Safety: the call has a cell for each name.
        self.taken_name.map(|name_index| unsafe { self.named_cells.add(name_index) })
    }

    pub(crate) fn write_user_frame(&self, frame_writer: &mut impl Write) -> core::fmt::Result {
        let callback_cell = self.taken_name.and(self.find_callback_cell());
        let first_named = self.positional_count + usize::from(callback_cell.is_some());
        let argument_views = callback_cell
            .into_iter()
            .chain((0..self.positional_count).map(|value_index| {
                // Safety: the call has that many values with no name.
                unsafe { self.positional_cells.add(value_index) }
            }))
            .chain(self.list_name_indexes().map(|name_index| {
                // Safety: the call has a cell for each name.
                unsafe { self.named_cells.add(name_index) }
            }))
            // Safety: the call's cells have values.
            .map(|value_cell| unsafe { view_cell(value_cell) });
        write_named_frame(
            b"call_user_func",
            argument_views,
            first_named,
            |shown_index| {
                self.list_name_indexes()
                    .nth(shown_index)
                    .map_or(b"", |name_index| self.name_list.find_name(name_index))
            },
            frame_writer,
        )
    }
}

/// The call of `call_user_func` that `named_state` keeps, as a stack trace
/// shows it.
///
/// # Safety
/// The state is one [`nphp_place_arguments`] left, for such a call.
pub(crate) unsafe fn write_user_call(
    named_state: &NamedState,
    frame_writer: &mut impl Write,
) -> core::fmt::Result {
    let name_list = NameList {
        list_start: named_state.user_names as *const u8,
    };
    let positional_count = name_list.count_positional();
    let first_cell = named_state.user_cells as *const ValueCell;
    let taken_name = (positional_count == 0)
        .then(|| name_list.list_names().position(|argument_name| argument_name == b"callback"))
        .flatten();
    LeftValues {
        positional_cells: first_cell,
        positional_count,
        // Safety: the values with names follow the others.
        named_cells: unsafe { first_cell.add(positional_count) },
        name_list,
        taken_name,
    }
    .write_user_frame(frame_writer)
}

