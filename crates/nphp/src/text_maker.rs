//! What makes a string bit by bit, for PHP's functions that print a value
//! or format one (epic 20, story 2), in both modes: the first bytes wait on
//! the stack, so a short string is made once, with its length known. The
//! same bytes can go to the script's output instead, a piece at a time.

use crate::array_blocks::ArrayValue;
use crate::array_items::{ItemValue, KeyBlock};
use crate::value_rules::{FunctionFailure, format_integer};
use core::mem::MaybeUninit;

/// How many bytes wait before they are written.
const ROOM_SIZE: usize = 512;
/// How many bytes [`TextMaker::push_repeated`] adds at once.
const REPEATED_STEP: usize = 64;
/// How many of them are written at once when they are few.
const SHORT_STEP: usize = 16;

/// The longest string that waits on the stack while it is written.
const SHORT_SIZE: usize = 32;

/// Where a string a function makes goes. A closure makes one of bytes that
/// are written: in interpreter mode a short string waits on the stack for
/// it, as the closure may have a string to write it over.
pub(crate) trait TextPlace: Sized {
    /// The string of these bytes; `None` when there is no memory for it.
    fn copy_text(self, made_bytes: &[u8]) -> Option<ItemValue>;

    /// The string of `made_length` bytes that `write_bytes` writes.
    fn fill_text(
        self,
        made_length: usize,
        write_bytes: impl FnOnce(&mut [u8]),
    ) -> Option<ItemValue>;

    /// A full list of `item_count` values that nothing needs any more, for
    /// a function that gives a list: each is written over next.
    #[inline(always)]
    fn take_spare_list(self, _item_count: usize) -> Option<ArrayValue> {
        None
    }
}

impl<MakeOnce: FnOnce(&[u8]) -> Option<ItemValue>> TextPlace for MakeOnce {
    #[inline(always)]
    fn copy_text(self, made_bytes: &[u8]) -> Option<ItemValue> {
        self(made_bytes)
    }

    #[inline(always)]
    fn fill_text(
        self,
        made_length: usize,
        write_bytes: impl FnOnce(&mut [u8]),
    ) -> Option<ItemValue> {
        if cfg!(nphp_runtime) {
            return ItemValue::create_exact(made_length, write_bytes);
        }
        fill_short_text(made_length, write_bytes, |made_bytes| match made_bytes {
            &[made_byte] => ItemValue::create_character(made_byte),
            _ => self(made_bytes),
        })
    }
}

/// A string of `made_length` bytes that `write_bytes` writes, given to
/// `use_bytes` when it is short, with no string made of it.
#[inline(always)]
pub(crate) fn fill_short_text(
    made_length: usize,
    write_bytes: impl FnOnce(&mut [u8]),
    use_bytes: impl FnOnce(&[u8]) -> Option<ItemValue>,
) -> Option<ItemValue> {
    if made_length > SHORT_SIZE {
        return ItemValue::create_exact(made_length, write_bytes);
    }
    let mut short_bytes = [0; SHORT_SIZE];
    let made_bytes = &mut short_bytes[..made_length];
    write_bytes(made_bytes);
    use_bytes(made_bytes)
}

/// Where the bytes go that don't wait any more.
pub(crate) type OutputSink<'sink> = &'sink mut dyn FnMut(&[u8]);

pub(crate) struct TextMaker<'sink> {
    room_bytes: [MaybeUninit<u8>; ROOM_SIZE],
    used_count: usize,
    /// The string so far, once it was longer than the room.
    made_text: Option<ItemValue>,
    output_sink: Option<OutputSink<'sink>>,
    /// There was no memory for the string: nothing more is added.
    is_failed: bool,
}

impl<'sink> TextMaker<'sink> {
    /// One that makes a string.
    #[inline(always)]
    pub(crate) fn create_maker() -> TextMaker<'sink> {
        TextMaker {
            room_bytes: [MaybeUninit::uninit(); ROOM_SIZE],
            used_count: 0,
            made_text: None,
            output_sink: None,
            is_failed: false,
        }
    }

    /// One whose bytes are printed.
    pub(crate) fn create_printer(output_sink: OutputSink<'sink>) -> TextMaker<'sink> {
        TextMaker {
            output_sink: Some(output_sink),
            ..TextMaker::create_maker()
        }
    }

    pub(crate) fn has_failed(&self) -> bool {
        self.is_failed
    }

    #[cfg_attr(nphp_shares_writers, inline(never))]
    #[cfg_attr(not(nphp_shares_writers), inline(always))]
    pub(crate) fn push_bytes(&mut self, pushed_bytes: &[u8]) {
        let Some(free_bytes) = self
            .room_bytes
            .get_mut(self.used_count..self.used_count + pushed_bytes.len())
        else {
            return self.push_long_bytes(pushed_bytes);
        };
        // Safety: there is room for them.
        unsafe { copy_short_bytes(free_bytes.as_mut_ptr().cast::<u8>(), pushed_bytes) };
        self.used_count += pushed_bytes.len();
    }

    #[cfg_attr(nphp_shares_writers, inline(never))]
    #[cfg_attr(not(nphp_shares_writers), inline(always))]
    pub(crate) fn push_byte(&mut self, pushed_byte: u8) {
        self.push_bytes(&[pushed_byte]);
    }

    /// Bytes there is no room for.
    #[cold]
    #[inline(never)]
    fn push_long_bytes(&mut self, pushed_bytes: &[u8]) {
        self.flush_room();
        if pushed_bytes.len() < ROOM_SIZE {
            return self.push_bytes(pushed_bytes);
        }
        self.is_failed |= !write_out(&mut self.output_sink, &mut self.made_text, pushed_bytes);
    }

    /// A byte `byte_count` times.
    #[cfg_attr(nphp_shares_writers, inline(never))]
    #[cfg_attr(not(nphp_shares_writers), inline(always))]
    pub(crate) fn push_repeated(&mut self, repeated_byte: u8, byte_count: usize) {
        // Most are a few: written at once, with what comes next over the rest.
        if byte_count <= SHORT_STEP
            && let Some(free_bytes) = self
                .room_bytes
                .get_mut(self.used_count..self.used_count + SHORT_STEP)
        {
            free_bytes.write_copy_of_slice(&[repeated_byte; SHORT_STEP]);
            self.used_count += byte_count;
            return;
        }
        self.push_many(repeated_byte, byte_count);
    }

    #[inline(never)]
    fn push_many(&mut self, repeated_byte: u8, byte_count: usize) {
        let step_bytes = [repeated_byte; REPEATED_STEP];
        let mut left_count = byte_count;
        while left_count > 0 && !self.is_failed {
            let step_count = left_count.min(REPEATED_STEP);
            self.push_bytes(&step_bytes[..step_count]);
            left_count -= step_count;
        }
    }

    pub(crate) fn push_integer(&mut self, integer_value: i64) {
        let mut integer_buffer = [0; 20];
        self.push_bytes(format_integer(integer_value, &mut integer_buffer));
    }

    fn flush_room(&mut self) {
        let used_count = core::mem::take(&mut self.used_count);
        // Safety: the bytes before `used_count` were written.
        let waiting_bytes = unsafe {
            core::slice::from_raw_parts(self.room_bytes.as_ptr().cast::<u8>(), used_count)
        };
        self.is_failed |= !write_out(&mut self.output_sink, &mut self.made_text, waiting_bytes);
    }

    /// Prints what still waits.
    pub(crate) fn finish_output(&mut self) {
        self.flush_room();
    }

    /// The string: the maker isn't used after it (and not moved, which would
    /// copy its room).
    #[inline(always)]
    pub(crate) fn finish_text(&mut self) -> Result<ItemValue, FunctionFailure<'static>> {
        if self.made_text.is_none() && !self.is_failed {
            // Safety: the bytes before `used_count` were written.
            let made_bytes = unsafe {
                core::slice::from_raw_parts(self.room_bytes.as_ptr().cast::<u8>(), self.used_count)
            };
            return KeyBlock::copy_bytes(made_bytes)
                .map(ItemValue::create_text)
                .ok_or_else(fail_text);
        }
        self.finish_long_text()
    }

    /// [`Self::finish_text`] with `make_text` for a string that never left
    /// the room.
    #[inline(always)]
    pub(crate) fn finish_with(
        &mut self,
        make_text: impl TextPlace,
    ) -> Result<ItemValue, FunctionFailure<'static>> {
        if self.made_text.is_some() || self.is_failed {
            return self.finish_long_text();
        }
        // Safety: the bytes before `used_count` were written.
        let made_bytes = unsafe {
            core::slice::from_raw_parts(self.room_bytes.as_ptr().cast::<u8>(), self.used_count)
        };
        match made_bytes {
            &[made_byte] => ItemValue::create_character(made_byte),
            _ => make_text.copy_text(made_bytes),
        }
        .ok_or_else(fail_text)
    }

    #[cold]
    #[inline(never)]
    fn finish_long_text(&mut self) -> Result<ItemValue, FunctionFailure<'static>> {
        if !self.is_failed {
            self.flush_room();
        }
        match self.made_text.take() {
            Some(made_text) if !self.is_failed => Ok(made_text),
            _ => Err(fail_text()),
        }
    }
}

impl core::fmt::Write for TextMaker<'_> {
    fn write_str(&mut self, written_text: &str) -> core::fmt::Result {
        self.push_bytes(written_text.as_bytes());
        Ok(())
    }
}

/// Prints bytes, or adds them to the string; whether there was memory for
/// them.
fn write_out(
    output_sink: &mut Option<OutputSink<'_>>,
    made_text: &mut Option<ItemValue>,
    written_bytes: &[u8],
) -> bool {
    if let Some(output_sink) = output_sink {
        if !written_bytes.is_empty() {
            output_sink(written_bytes);
        }
        return true;
    }
    match made_text {
        Some(made_text) => made_text.append_text(written_bytes),
        None => {
            *made_text = KeyBlock::copy_bytes(written_bytes).map(ItemValue::create_text);
            made_text.is_some()
        }
    }
}

/// Copies bytes. Most are a few: two copies, of the first ones and of the
/// last, take less than a call.
///
/// # Safety
/// There is room for them at `target_start`.
#[inline(always)]
pub(crate) unsafe fn copy_short_bytes(target_start: *mut u8, copied_bytes: &[u8]) {
    let byte_count = copied_bytes.len();
    let source_start = copied_bytes.as_ptr();
    // Safety: both have `byte_count` bytes, and each copy is inside them.
    unsafe {
        match byte_count {
            0 => {}
            1 => *target_start = *source_start,
            2..4 => copy_both_ends::<u16>(target_start, source_start, byte_count),
            4..8 => copy_both_ends::<u32>(target_start, source_start, byte_count),
            8..=16 => copy_both_ends::<u64>(target_start, source_start, byte_count),
            17..=32 => copy_both_ends::<[u64; 2]>(target_start, source_start, byte_count),
            _ => core::ptr::copy_nonoverlapping(source_start, target_start, byte_count),
        }
    }
}

/// The first bytes and the last, as one `Piece` each.
///
/// # Safety
/// Both have `byte_count` bytes, no fewer than a `Piece`.
#[inline(always)]
unsafe fn copy_both_ends<Piece: Copy>(
    target_start: *mut u8,
    source_start: *const u8,
    byte_count: usize,
) {
    let last_offset = byte_count - size_of::<Piece>();
    // Safety: the caller's promise.
    unsafe {
        let first_piece = source_start.cast::<Piece>().read_unaligned();
        let last_piece = source_start
            .add(last_offset)
            .cast::<Piece>()
            .read_unaligned();
        target_start.cast::<Piece>().write_unaligned(first_piece);
        target_start
            .add(last_offset)
            .cast::<Piece>()
            .write_unaligned(last_piece);
    }
}

/// There is no memory for a string.
#[cold]
pub(crate) fn fail_text() -> FunctionFailure<'static> {
    FunctionFailure::OperationFailed(crate::script_memory::find_text_failure())
}
