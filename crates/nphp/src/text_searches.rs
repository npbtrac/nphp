//! Looking for bytes in a string, and comparing two (epic 20, story 3),
//! written once for both modes: what PHP's functions for it have in common,
//! with no value of the script. `text_parts.rs` has the functions.

use core::arch::x86_64::*;

/// How many bytes are compared at once.
const BLOCK_SIZE: usize = 16;

/// 16 bytes at a place, with zeros after the string's end.
#[inline(always)]
fn read_block(text_bytes: &[u8], start_offset: usize) -> __m128i {
    let left_bytes = text_bytes.get(start_offset..).unwrap_or_default();
    let left_count = left_bytes.len();
    let block_start = left_bytes.as_ptr();
    // Safety: each read is inside the bytes that are left.
    unsafe {
        if left_count >= BLOCK_SIZE {
            return _mm_loadu_si128(block_start.cast());
        }
        if left_count >= 8 {
            let first_word = block_start.cast::<u64>().read_unaligned();
            let last_word = block_start
                .add(left_count - 8)
                .cast::<u64>()
                .read_unaligned();
            // The bytes that both have are left out of the last ones.
            let last_bytes = (last_word >> 1) >> (8 * (BLOCK_SIZE - left_count) - 1);
            return _mm_set_epi64x(last_bytes as i64, first_word as i64);
        }
        _mm_set_epi64x(0, read_short_word(left_bytes) as i64)
    }
}

/// A bit for each of the 16 places from `start_offset` on where one of
/// these bytes is in the string.
#[inline(always)]
pub(crate) fn find_any_places(
    text_bytes: &[u8],
    start_offset: usize,
    searched_bytes: impl Iterator<Item = u8>,
) -> u32 {
    let text_block = read_block(text_bytes, start_offset);
    // Safety: every x86-64 processor has these.
    let same_places = unsafe {
        let same_block = searched_bytes.fold(_mm_setzero_si128(), |same_block, searched_byte| {
            _mm_or_si128(
                same_block,
                _mm_cmpeq_epi8(text_block, _mm_set1_epi8(searched_byte as i8)),
            )
        });
        _mm_movemask_epi8(same_block) as u32
    };
    // The zeros after the string's end are none of its bytes.
    let left_count = text_bytes.len().saturating_sub(start_offset);
    if left_count < BLOCK_SIZE {
        same_places & ((1 << left_count) - 1)
    } else {
        same_places
    }
}

/// Up to 7 bytes, and zeros.
#[inline(always)]
fn read_short_word(short_bytes: &[u8]) -> u64 {
    let byte_count = short_bytes.len();
    let read_byte = |byte_index: usize| u64::from(short_bytes[byte_index]);
    if byte_count >= 4 {
        // Safety: both reads are inside the bytes.
        let [first_half, last_half] = unsafe {
            [0, byte_count - 4].map(|half_offset| {
                u64::from(
                    short_bytes
                        .as_ptr()
                        .add(half_offset)
                        .cast::<u32>()
                        .read_unaligned(),
                )
            })
        };
        return first_half | last_half << (8 * (byte_count - 4));
    }
    if byte_count == 0 {
        return 0;
    }
    // The three are the same byte when there is one.
    read_byte(0)
        | read_byte(byte_count / 2) << (8 * (byte_count / 2))
        | read_byte(byte_count - 1) << (8 * (byte_count - 1))
}

/// A string in one of `wanted_length` bytes, 8 at most and more than it
/// has, with `pad_byte` before it (`IS_LEFT`) or after it: the bytes after
/// the string's end are any.
#[inline(always)]
pub(crate) fn pad_short<const IS_LEFT: bool>(
    text_bytes: &[u8],
    wanted_length: usize,
    pad_byte: u8,
) -> [u8; 8] {
    let text_word = read_short_word(text_bytes);
    let pad_word = u64::from(pad_byte) * 0x0101_0101_0101_0101;
    let made_word = if IS_LEFT {
        let pad_bits = 8 * (wanted_length - text_bytes.len()) as u32;
        // Only an empty string moves by all 64 bits: it stays 0.
        pad_word >> (64 - pad_bits) | text_word.wrapping_shl(pad_bits)
    } else {
        text_word | pad_word << (8 * text_bytes.len())
    };
    made_word.to_le_bytes()
}

/// The letters from A to Z as those from a to z.
#[inline(always)]
fn lower_block(block_bytes: __m128i) -> __m128i {
    // Safety: every x86-64 processor has these.
    unsafe {
        // As signed numbers, only A to Z are below `z - Z - 128 + 26` then.
        let moved_bytes = _mm_add_epi8(block_bytes, _mm_set1_epi8((128 - b'A' as i32) as i8));
        let is_upper = _mm_cmplt_epi8(moved_bytes, _mm_set1_epi8(-128 + 26));
        _mm_or_si128(block_bytes, _mm_and_si128(is_upper, _mm_set1_epi8(0x20)))
    }
}

/// A block of a string as it is compared: with small letters when the case
/// is `IGNORED`.
#[inline(always)]
fn read_compared<const IGNORED: bool>(text_bytes: &[u8], start_offset: usize) -> __m128i {
    let block_bytes = read_block(text_bytes, start_offset);
    if IGNORED {
        lower_block(block_bytes)
    } else {
        block_bytes
    }
}

/// A byte as it is compared.
#[inline(always)]
fn lower_byte<const IGNORED: bool>(text_byte: u8) -> u8 {
    if IGNORED {
        text_byte.to_ascii_lowercase()
    } else {
        text_byte
    }
}

/// The bytes looked for, not none of them, ready to be compared.
struct SearchedStart {
    /// The first of them 16 times, and the last, which is so far after it.
    first_block: __m128i,
    last_block: __m128i,
    last_offset: usize,
}

impl SearchedStart {
    #[inline(always)]
    fn create_start<const IGNORED: bool>(searched_bytes: &[u8]) -> SearchedStart {
        let last_offset = searched_bytes.len() - 1;
        // Safety: every x86-64 processor has it.
        let repeat_byte = |byte_offset: usize| unsafe {
            _mm_set1_epi8(lower_byte::<IGNORED>(searched_bytes[byte_offset]) as i8)
        };
        SearchedStart {
            first_block: repeat_byte(0),
            last_block: repeat_byte(last_offset),
            last_offset,
        }
    }

    /// Which of the 16 places from `start_offset` on have the first byte
    /// and, as far after it as in the bytes looked for, the last: a bit for
    /// each. `IS_WHOLE`: the caller knows that both blocks are inside the
    /// string.
    #[inline(always)]
    fn find_likely_places<const IGNORED: bool, const IS_WHOLE: bool>(
        &self,
        text_bytes: &[u8],
        start_offset: usize,
    ) -> u32 {
        let read_place = |block_offset: usize| {
            if !IS_WHOLE {
                return read_compared::<IGNORED>(text_bytes, block_offset);
            }
            debug_assert!(block_offset + BLOCK_SIZE <= text_bytes.len());
            // Safety: the caller's promise.
            let block_bytes =
                unsafe { _mm_loadu_si128(text_bytes.as_ptr().add(block_offset).cast()) };
            if IGNORED {
                lower_block(block_bytes)
            } else {
                block_bytes
            }
        };
        // Safety: every x86-64 processor has these.
        unsafe {
            _mm_movemask_epi8(_mm_and_si128(
                _mm_cmpeq_epi8(read_place(start_offset), self.first_block),
                _mm_cmpeq_epi8(read_place(start_offset + self.last_offset), self.last_block),
            )) as u32
        }
    }

    /// [`Self::find_likely_places`] of a whole string of at most 16 bytes,
    /// as it is compared: one read is enough.
    #[inline(always)]
    fn find_short_places(&self, text_block: __m128i) -> u32 {
        debug_assert!(self.last_offset < BLOCK_SIZE);
        // Safety: every x86-64 processor has these.
        let find_places = |searched_block: __m128i| unsafe {
            _mm_movemask_epi8(_mm_cmpeq_epi8(text_block, searched_block)) as u32
        };
        find_places(self.first_block) & (find_places(self.last_block) >> self.last_offset)
    }

    /// Whether the bytes at a likely place are those looked for. There are
    /// as many at least.
    #[inline(always)]
    fn is_found_at<const IGNORED: bool>(
        text_bytes: &[u8],
        place_offset: usize,
        searched_bytes: &[u8],
    ) -> bool {
        // The first and the last byte were compared already.
        if searched_bytes.len() <= 2 {
            return true;
        }
        // The first 16 of them at most, and a bit for each.
        let compared_places = u32::MAX >> (32 - searched_bytes.len().clamp(1, BLOCK_SIZE));
        // Safety: every x86-64 processor has these.
        let same_places = unsafe {
            _mm_movemask_epi8(_mm_cmpeq_epi8(
                read_compared::<IGNORED>(text_bytes, place_offset),
                read_compared::<IGNORED>(searched_bytes, 0),
            )) as u32
        };
        if same_places & compared_places != compared_places {
            return false;
        }
        searched_bytes.len() <= BLOCK_SIZE
            || is_rest_found::<IGNORED>(&text_bytes[place_offset..], searched_bytes)
    }
}

/// Whether a string starts with one of more than 16 bytes, when the first
/// 16 do.
#[inline(never)]
fn is_rest_found<const IGNORED: bool>(text_bytes: &[u8], searched_bytes: &[u8]) -> bool {
    find_difference::<IGNORED>(
        &text_bytes[BLOCK_SIZE..searched_bytes.len()],
        &searched_bytes[BLOCK_SIZE..],
    )
    .is_none()
}

/// The likely places ([`SearchedStart::find_likely_places`]) of a string
/// block by block, from its start on: `test_places` gets where a block
/// starts and its places, until it gives something.
#[inline(always)]
fn scan_places<const IGNORED: bool, Found>(
    text_bytes: &[u8],
    searched_start: &SearchedStart,
    mut test_places: impl FnMut(usize, u32) -> Option<Found>,
) -> Option<Found> {
    let place_count = text_bytes.len().checked_sub(searched_start.last_offset)?;
    let Some(last_offset) = place_count.checked_sub(BLOCK_SIZE) else {
        if place_count == 0 {
            return None;
        }
        let found_places = if text_bytes.len() <= BLOCK_SIZE {
            searched_start.find_short_places(read_compared::<IGNORED>(text_bytes, 0))
        } else {
            searched_start.find_likely_places::<IGNORED, false>(text_bytes, 0)
        };
        let likely_places = found_places & (u32::MAX >> (32 - place_count));
        return (likely_places != 0)
            .then(|| test_places(0, likely_places))
            .flatten();
    };
    // From here on a block that starts at `last_offset` or before is inside
    // the string, and so is the one `searched_start.last_offset` after it.
    let mut start_offset = 0;
    let mut asked_places = u32::MAX;
    loop {
        let likely_places = searched_start
            .find_likely_places::<IGNORED, true>(text_bytes, start_offset)
            & asked_places;
        if likely_places != 0
            && let Some(found_item) = test_places(start_offset, likely_places)
        {
            return Some(found_item);
        }
        if start_offset >= last_offset {
            return None;
        }
        start_offset += BLOCK_SIZE;
        // The last block has places that were looked at already.
        if start_offset > last_offset {
            asked_places = u32::MAX << (start_offset - last_offset);
            start_offset = last_offset;
        }
    }
}

/// Where `searched_bytes` are first in a string; an empty string is at its
/// start.
#[inline(always)]
pub(crate) fn find_first<const IGNORED: bool>(
    text_bytes: &[u8],
    searched_bytes: &[u8],
) -> Option<usize> {
    if searched_bytes.is_empty() {
        return Some(0);
    }
    // One byte in a short string: one comparison of 16 tells all.
    if !IGNORED
        && let &[searched_byte] = searched_bytes
        && let Some(short_block) = ShortBlock::create_block(text_bytes)
    {
        let found_places = short_block.find_byte_places(searched_byte);
        return (found_places != 0).then(|| found_places.trailing_zeros() as usize);
    }
    let searched_start = SearchedStart::create_start::<IGNORED>(searched_bytes);
    scan_places::<IGNORED, usize>(
        text_bytes,
        &searched_start,
        #[inline(always)]
        |start_offset, mut likely_places| {
            while likely_places != 0 {
                let place_offset = start_offset + likely_places.trailing_zeros() as usize;
                if SearchedStart::is_found_at::<IGNORED>(text_bytes, place_offset, searched_bytes) {
                    return Some(place_offset);
                }
                likely_places &= likely_places - 1;
            }
            None
        },
    )
}

/// Where they are last; an empty string is at its end.
pub(crate) fn find_last<const IGNORED: bool>(
    text_bytes: &[u8],
    searched_bytes: &[u8],
) -> Option<usize> {
    if searched_bytes.is_empty() {
        return Some(text_bytes.len());
    }
    let mut left_count = (text_bytes.len() + 1).checked_sub(searched_bytes.len())?;
    let searched_start = SearchedStart::create_start::<IGNORED>(searched_bytes);
    while left_count > 0 {
        // Blocks of 16 places that may start one are inside the string.
        let (start_offset, mut likely_places) = match left_count.checked_sub(BLOCK_SIZE) {
            Some(start_offset) => (
                start_offset,
                searched_start.find_likely_places::<IGNORED, true>(text_bytes, start_offset),
            ),
            None => (
                0,
                searched_start.find_likely_places::<IGNORED, false>(text_bytes, 0)
                    & (u32::MAX >> (32 - left_count)),
            ),
        };
        while likely_places != 0 {
            let place_index = likely_places.ilog2();
            let place_offset = start_offset + place_index as usize;
            if SearchedStart::is_found_at::<IGNORED>(text_bytes, place_offset, searched_bytes) {
                return Some(place_offset);
            }
            likely_places ^= 1 << place_index;
        }
        left_count = start_offset;
    }
    None
}

/// How many times `searched_bytes`, not empty, are in a string, none of
/// them over another.
pub(crate) fn count_places(text_bytes: &[u8], searched_bytes: &[u8]) -> usize {
    let mut found_count = 0;
    let searched_start = SearchedStart::create_start::<false>(searched_bytes);
    if searched_bytes.len() == 1 {
        scan_places::<false, ()>(text_bytes, &searched_start, |_, likely_places| {
            found_count += likely_places.count_ones() as usize;
            None
        });
        return found_count;
    }
    // Where the one after the last found may start.
    let mut next_offset = 0;
    scan_places::<false, ()>(
        text_bytes,
        &searched_start,
        #[inline(always)]
        |start_offset, mut likely_places| {
            while likely_places != 0 {
                let place_offset = start_offset + likely_places.trailing_zeros() as usize;
                if place_offset >= next_offset
                    && SearchedStart::is_found_at::<false>(text_bytes, place_offset, searched_bytes)
                {
                    found_count += 1;
                    next_offset = place_offset + searched_bytes.len();
                }
                likely_places &= likely_places - 1;
            }
            None
        },
    );
    found_count
}

/// A string of at most 16 bytes, to ask where a byte is.
pub(crate) struct ShortBlock {
    text_block: __m128i,
    used_places: u32,
}

impl ShortBlock {
    /// `None` for a longer string, or for one with no bytes.
    #[inline(always)]
    pub(crate) fn create_block(text_bytes: &[u8]) -> Option<ShortBlock> {
        (1..=BLOCK_SIZE)
            .contains(&text_bytes.len())
            .then(|| ShortBlock {
                text_block: read_block(text_bytes, 0),
                used_places: u32::MAX >> (32 - text_bytes.len()),
            })
    }

    /// A bit for each place that has the byte.
    #[inline(always)]
    pub(crate) fn find_byte_places(&self, text_byte: u8) -> u32 {
        // Safety: every x86-64 processor has these.
        let same_places = unsafe {
            _mm_movemask_epi8(_mm_cmpeq_epi8(
                self.text_block,
                _mm_set1_epi8(text_byte as i8),
            )) as u32
        };
        same_places & self.used_places
    }
}

/// What [`replace_once`] does with all strings in numbers of `$word_type`,
/// the first byte lowest and zeros after the last: the bytes made, as
/// another. No number is moved by all its bits.
macro_rules! replace_in_word {
    (
        $word_type:ty,
        ($text_word:expr, $searched_word:expr, $replacing_word:expr),
        ($place_offset:expr, $searched_length:expr, $replacing_length:expr)
    ) => {{
        let place_bits = 8 * $place_offset as u32;
        let left_word = $text_word >> place_bits;
        // One bit less, then one more: `$searched_length` is not 0.
        let searched_bits = 8 * $searched_length as u32 - 1;
        if left_word & (<$word_type>::MAX >> (<$word_type>::BITS - 1 - searched_bits))
            != $searched_word
        {
            return None;
        }
        // Nothing is left when the last bytes were replaced, wherever the
        // nothing goes then.
        let rest_word = left_word >> searched_bits >> 1;
        let rest_bits = place_bits + 8 * $replacing_length as u32;
        $text_word & !(<$word_type>::MAX << place_bits)
            | $replacing_word.wrapping_shl(place_bits)
            | rest_word.wrapping_shl(rest_bits)
    }};
}

/// Room for what [`replace_once`] makes.
pub(crate) type ReplacedRoom = [u8; 3 * BLOCK_SIZE];

/// Writes a string of at most 16 bytes with `replacing_bytes`, as few, in
/// the place of `searched_bytes`, and gives how long it is; `None` when they
/// are in it more than once or not at all, or a string is longer or empty.
///
/// Up to 16 bytes are put together as a number, with one write at the end:
/// whoever reads them, all at once, waits for no other.
#[inline(always)]
pub(crate) fn replace_once(
    text_bytes: &[u8],
    searched_bytes: &[u8],
    replacing_bytes: &[u8],
    made_bytes: &mut ReplacedRoom,
) -> Option<usize> {
    let (text_length, searched_length, replacing_length) = (
        text_bytes.len(),
        searched_bytes.len(),
        replacing_bytes.len(),
    );
    if text_length > BLOCK_SIZE
        || replacing_length > BLOCK_SIZE
        || searched_length == 0
        || searched_length > text_length
    {
        return None;
    }
    let made_length = text_length - searched_length + replacing_length;
    let text_block = read_block(text_bytes, 0);
    let place_count = text_length - searched_length + 1;
    let likely_places = SearchedStart::create_start::<false>(searched_bytes)
        .find_short_places(text_block)
        & (u32::MAX >> (32 - place_count));
    if !likely_places.is_power_of_two() {
        return None;
    }
    let place_offset = likely_places.trailing_zeros();
    let (searched_block, replacing_block) = (
        read_block(searched_bytes, 0),
        read_block(replacing_bytes, 0),
    );
    let mut write_block = |block_offset: usize, block_bytes: __m128i| {
        let block_place = &mut made_bytes[block_offset..block_offset + BLOCK_SIZE];
        // Safety: the place has 16 bytes.
        unsafe { _mm_storeu_si128(block_place.as_mut_ptr().cast(), block_bytes) };
    };
    if made_length > BLOCK_SIZE {
        let place_offset = place_offset as usize;
        if !SearchedStart::is_found_at::<false>(text_bytes, place_offset, searched_bytes) {
            return None;
        }
        // Each block over the bytes of the one before that aren't kept.
        write_block(0, text_block);
        write_block(place_offset, replacing_block);
        write_block(
            place_offset + replacing_length,
            read_block(text_bytes, place_offset + searched_length),
        );
        return Some(made_length);
    }
    // Safety: every x86-64 processor has these, and 16 bytes are 16 bytes.
    let made_block = unsafe {
        if text_length <= 8 && made_length <= 8 {
            let made_word = replace_in_word!(
                u64,
                (
                    _mm_cvtsi128_si64(text_block) as u64,
                    _mm_cvtsi128_si64(searched_block) as u64,
                    _mm_cvtsi128_si64(replacing_block) as u64
                ),
                (place_offset, searched_length, replacing_length)
            );
            _mm_cvtsi64_si128(made_word as i64)
        } else {
            let made_word = replace_in_word!(
                u128,
                (
                    core::mem::transmute::<__m128i, u128>(text_block),
                    core::mem::transmute::<__m128i, u128>(searched_block),
                    core::mem::transmute::<__m128i, u128>(replacing_block)
                ),
                (place_offset, searched_length, replacing_length)
            );
            _mm_set_epi64x((made_word >> 64) as i64, made_word as i64)
        }
    };
    write_block(0, made_block);
    Some(made_length)
}

/// Gives `visit_place` each place of `searched_bytes`, not empty, in a
/// string, none of them over another, from the first on, until it gives
/// `false`.
#[inline(always)]
pub(crate) fn visit_places<const IGNORED: bool>(
    text_bytes: &[u8],
    searched_bytes: &[u8],
    mut visit_place: impl FnMut(usize) -> bool,
) {
    let searched_start = SearchedStart::create_start::<IGNORED>(searched_bytes);
    let is_single = searched_bytes.len() == 1;
    // Where the one after the last found may start.
    let mut next_offset = 0;
    scan_places::<IGNORED, ()>(
        text_bytes,
        &searched_start,
        #[inline(always)]
        |start_offset, mut likely_places| {
            while likely_places != 0 {
                let place_offset = start_offset + likely_places.trailing_zeros() as usize;
                let is_found = is_single
                    || (place_offset >= next_offset
                        && SearchedStart::is_found_at::<IGNORED>(
                            text_bytes,
                            place_offset,
                            searched_bytes,
                        ));
                if is_found {
                    if !visit_place(place_offset) {
                        return Some(());
                    }
                    next_offset = place_offset + searched_bytes.len();
                }
                likely_places &= likely_places - 1;
            }
            None
        },
    );
}

/// [`change_case`] of 16 bytes.
#[inline(always)]
fn change_block<const IS_UPPER: bool>(block_bytes: __m128i) -> __m128i {
    let first_letter = if IS_UPPER { b'a' } else { b'A' };
    // Safety: every x86-64 processor has these.
    unsafe {
        // As in `lower_block`.
        let moved_bytes = _mm_add_epi8(
            block_bytes,
            _mm_set1_epi8((128 - i32::from(first_letter)) as i8),
        );
        let is_changed = _mm_cmplt_epi8(moved_bytes, _mm_set1_epi8(-128 + 26));
        _mm_xor_si128(block_bytes, _mm_and_si128(is_changed, _mm_set1_epi8(0x20)))
    }
}

/// [`change_case`] of a string of 16 bytes at most, in one write; what is
/// after them is 0.
#[inline(always)]
pub(crate) fn change_short_case<const IS_UPPER: bool>(text_bytes: &[u8]) -> [u8; BLOCK_SIZE] {
    let mut short_bytes = [0; BLOCK_SIZE];
    // Safety: the block has as many bytes.
    unsafe {
        _mm_storeu_si128(
            short_bytes.as_mut_ptr().cast(),
            change_block::<IS_UPPER>(read_block(text_bytes, 0)),
        );
    }
    short_bytes
}

/// Writes a string with its letters from a to z as those from A to Z
/// (`IS_UPPER`), or the other way round, into as many bytes.
#[inline(always)]
pub(crate) fn change_case<const IS_UPPER: bool>(text_bytes: &[u8], made_bytes: &mut [u8]) {
    let text_length = text_bytes.len().min(made_bytes.len());
    let Some(last_offset) = text_length.checked_sub(BLOCK_SIZE) else {
        let short_bytes = change_short_case::<IS_UPPER>(text_bytes);
        // Safety: there is room for them.
        unsafe {
            crate::text_maker::copy_short_bytes(
                made_bytes.as_mut_ptr(),
                &short_bytes[..text_length],
            );
        }
        return;
    };
    let mut start_offset = 0;
    loop {
        // The last block may have bytes that were written already.
        let block_offset = start_offset.min(last_offset);
        // Safety: the block is inside both.
        unsafe {
            let block_bytes = _mm_loadu_si128(text_bytes.as_ptr().add(block_offset).cast());
            _mm_storeu_si128(
                made_bytes.as_mut_ptr().add(block_offset).cast(),
                change_block::<IS_UPPER>(block_bytes),
            );
        }
        if start_offset >= last_offset {
            return;
        }
        start_offset += BLOCK_SIZE;
    }
}

/// The first place where two strings of one length differ.
#[inline(always)]
pub(crate) fn find_difference<const IGNORED: bool>(
    first_bytes: &[u8],
    second_bytes: &[u8],
) -> Option<usize> {
    debug_assert_eq!(first_bytes.len(), second_bytes.len());
    let mut start_offset = 0;
    while start_offset < first_bytes.len() {
        // Safety: every x86-64 processor has these.
        let same_places = unsafe {
            _mm_movemask_epi8(_mm_cmpeq_epi8(
                read_compared::<IGNORED>(first_bytes, start_offset),
                read_compared::<IGNORED>(second_bytes, start_offset),
            )) as u32
        };
        if same_places != 0xFFFF {
            return Some(start_offset + same_places.trailing_ones() as usize);
        }
        start_offset += BLOCK_SIZE;
    }
    None
}

/// Two strings compared, up to `most_count` bytes of each: how far apart
/// the first two bytes are that differ, or, without any, -1 or 1 for which
/// one is shorter.
#[inline(always)]
pub(crate) fn compare_bytes<const IGNORED: bool>(
    first_bytes: &[u8],
    second_bytes: &[u8],
    most_count: usize,
) -> i64 {
    let first_bytes = &first_bytes[..first_bytes.len().min(most_count)];
    let second_bytes = &second_bytes[..second_bytes.len().min(most_count)];
    let shared_count = first_bytes.len().min(second_bytes.len());
    match find_difference::<IGNORED>(&first_bytes[..shared_count], &second_bytes[..shared_count]) {
        Some(place_offset) => {
            i64::from(lower_byte::<IGNORED>(first_bytes[place_offset]))
                - i64::from(lower_byte::<IGNORED>(second_bytes[place_offset]))
        }
        None => first_bytes.len().cmp(&second_bytes.len()) as i64,
    }
}

/// A set of bytes: a bit for each.
pub(crate) struct ByteSet([u64; 4]);

impl ByteSet {
    pub(crate) fn create_set(set_bytes: &[u8]) -> ByteSet {
        let mut byte_set = ByteSet([0; 4]);
        for &set_byte in set_bytes {
            byte_set.add_byte(set_byte);
        }
        byte_set
    }

    pub(crate) fn add_byte(&mut self, set_byte: u8) {
        self.0[usize::from(set_byte >> 6)] |= 1 << (set_byte & 63);
    }

    #[inline(always)]
    pub(crate) fn has_byte(&self, text_byte: u8) -> bool {
        self.0[usize::from(text_byte >> 6)] >> (text_byte & 63) & 1 != 0
    }

    /// Its bytes, from the least on.
    #[inline(always)]
    pub(crate) fn list_bytes(&self) -> impl Iterator<Item = u8> {
        self.0
            .into_iter()
            .zip([0u8, 64, 128, 192])
            .flat_map(|(mut left_bits, first_byte)| {
                core::iter::from_fn(move || {
                    let bit_index = left_bits.trailing_zeros() as u8;
                    left_bits &= left_bits.checked_sub(1)?;
                    Some(first_byte + bit_index)
                })
            })
    }

    /// Every byte that isn't in it.
    pub(crate) fn flip_set(&self) -> ByteSet {
        ByteSet(self.0.map(|set_bits| !set_bits))
    }

    /// How many bytes a string starts with that are all in the set
    /// (`IS_IN`), or all not in it.
    #[inline(always)]
    pub(crate) fn count_start<const IS_IN: bool>(&self, text_bytes: &[u8]) -> usize {
        text_bytes
            .iter()
            .position(|&text_byte| self.has_byte(text_byte) != IS_IN)
            .unwrap_or(text_bytes.len())
    }
}

/// PHP's natural order (`strnatcmp_ex`): numbers in the strings are
/// compared as numbers, and spaces are passed by.
pub(crate) fn compare_naturally(
    first_bytes: &[u8],
    second_bytes: &[u8],
    ignores_case: bool,
) -> i64 {
    if first_bytes.is_empty() || second_bytes.is_empty() {
        return first_bytes.len().cmp(&second_bytes.len()) as i64;
    }
    // A string ends with a zero byte that is no part of it.
    let read_byte =
        |text_bytes: &[u8], place_offset: usize| text_bytes.get(place_offset).copied().unwrap_or(0);
    let pass_zeros = |text_bytes: &[u8]| {
        let mut place_offset = 0;
        while text_bytes[place_offset] == b'0'
            && read_byte(text_bytes, place_offset + 1).is_ascii_digit()
        {
            place_offset += 1;
        }
        place_offset
    };
    let mut first_offset = pass_zeros(first_bytes);
    let mut second_offset = pass_zeros(second_bytes);
    loop {
        while crate::text_scans::is_space(read_byte(first_bytes, first_offset)) {
            first_offset += 1;
        }
        while crate::text_scans::is_space(read_byte(second_bytes, second_offset)) {
            second_offset += 1;
        }
        let mut first_byte = read_byte(first_bytes, first_offset);
        let mut second_byte = read_byte(second_bytes, second_offset);
        if first_byte.is_ascii_digit() && second_byte.is_ascii_digit() {
            // After a zero the first digit that differs decides, as after a
            // point; else the longer number, and then that digit.
            let is_fraction = first_byte == b'0' || second_byte == b'0';
            let mut digit_order = 0;
            loop {
                let first_digit = read_byte(first_bytes, first_offset);
                let second_digit = read_byte(second_bytes, second_offset);
                match (first_digit.is_ascii_digit(), second_digit.is_ascii_digit()) {
                    (false, false) => break,
                    (false, true) => return -1,
                    (true, false) => return 1,
                    (true, true) if digit_order == 0 => {
                        digit_order = first_digit.cmp(&second_digit) as i64;
                        if is_fraction && digit_order != 0 {
                            return digit_order;
                        }
                    }
                    (true, true) => {}
                }
                first_offset += 1;
                second_offset += 1;
            }
            if digit_order != 0 {
                return digit_order;
            }
            match (
                first_offset == first_bytes.len(),
                second_offset == second_bytes.len(),
            ) {
                (true, true) => return 0,
                (true, false) => return -1,
                (false, true) => return 1,
                (false, false) => {}
            }
            first_byte = first_bytes[first_offset];
            second_byte = second_bytes[second_offset];
        }
        if ignores_case {
            first_byte = first_byte.to_ascii_uppercase();
            second_byte = second_byte.to_ascii_uppercase();
        }
        if first_byte != second_byte {
            return first_byte.cmp(&second_byte) as i64;
        }
        first_offset += 1;
        second_offset += 1;
        match (
            first_offset >= first_bytes.len(),
            second_offset >= second_bytes.len(),
        ) {
            (true, true) => return 0,
            (true, false) => return -1,
            (false, true) => return 1,
            (false, false) => {}
        }
    }
}

#[cfg(test)]
mod text_searches_tests {
    use super::{
        ByteSet, compare_bytes, count_places, find_difference, find_first, find_last, read_block,
    };

    /// Strings of a few letters, of each length up to 40, so that what is
    /// searched is often nearly there.
    fn list_texts(letter_count: u64) -> Vec<Vec<u8>> {
        let mut random_state = 88_172_645_463_325_252_u64;
        (0..400usize)
            .map(|text_index| {
                (0..text_index % 41)
                    .map(|_| {
                        random_state ^= random_state << 13;
                        random_state ^= random_state >> 7;
                        random_state ^= random_state << 17;
                        b"aAbB\0\xC1zZ@[`{"[(random_state >> 20) as usize % letter_count as usize]
                    })
                    .collect()
            })
            .collect()
    }

    fn find_simply(text_bytes: &[u8], searched_bytes: &[u8]) -> Vec<usize> {
        (0..=text_bytes.len())
            .filter(|&place_offset| text_bytes[place_offset..].starts_with(searched_bytes))
            .collect()
    }

    #[test]
    fn finds_as_a_simple_search_does() {
        for text_items in [list_texts(3), list_texts(12)] {
            let short_items: Vec<&[u8]> = text_items
                .iter()
                .take(120)
                .map(|text_bytes| &text_bytes[..text_bytes.len().min(5)])
                .collect();
            for text_bytes in &text_items {
                let lower_text = text_bytes.to_ascii_lowercase();
                for searched_bytes in &short_items {
                    let found_places = find_simply(text_bytes, searched_bytes);
                    assert_eq!(
                        find_first::<false>(text_bytes, searched_bytes),
                        found_places.first().copied()
                    );
                    assert_eq!(
                        find_last::<false>(text_bytes, searched_bytes),
                        found_places.last().copied()
                    );
                    let lower_searched = searched_bytes.to_ascii_lowercase();
                    let lower_places = find_simply(&lower_text, &lower_searched);
                    assert_eq!(
                        find_first::<true>(text_bytes, searched_bytes),
                        lower_places.first().copied()
                    );
                    assert_eq!(
                        find_last::<true>(text_bytes, searched_bytes),
                        lower_places.last().copied()
                    );
                    if !searched_bytes.is_empty() {
                        let mut next_place = 0;
                        let place_count = found_places
                            .iter()
                            .filter(|&&found_place| {
                                let is_apart = found_place >= next_place;
                                if is_apart {
                                    next_place = found_place + searched_bytes.len();
                                }
                                is_apart
                            })
                            .count();
                        assert_eq!(count_places(text_bytes, searched_bytes), place_count);
                    }
                }
            }
        }
    }

    #[test]
    fn compares_as_a_simple_loop_does() {
        let text_items = list_texts(4);
        for first_bytes in &text_items {
            for second_bytes in &text_items[..200] {
                let shared_count = first_bytes.len().min(second_bytes.len());
                let first_difference =
                    (0..shared_count).find(|&offset| first_bytes[offset] != second_bytes[offset]);
                assert_eq!(
                    find_difference::<false>(
                        &first_bytes[..shared_count],
                        &second_bytes[..shared_count]
                    ),
                    first_difference
                );
                let simple_order = match first_difference {
                    Some(offset) => {
                        i64::from(first_bytes[offset]) - i64::from(second_bytes[offset])
                    }
                    None => first_bytes.len().cmp(&second_bytes.len()) as i64,
                };
                assert_eq!(
                    compare_bytes::<false>(first_bytes, second_bytes, usize::MAX),
                    simple_order
                );
                assert_eq!(
                    compare_bytes::<true>(first_bytes, second_bytes, usize::MAX),
                    compare_bytes::<false>(
                        &first_bytes.to_ascii_lowercase(),
                        &second_bytes.to_ascii_lowercase(),
                        usize::MAX
                    )
                );
            }
        }
    }

    #[test]
    fn reads_blocks_of_every_length() {
        let text_bytes: Vec<u8> = (1..=40).collect();
        for text_length in 0..=text_bytes.len() {
            for start_offset in 0..=text_length {
                let mut block_bytes = [0u8; 16];
                // Safety: 16 bytes are written.
                unsafe {
                    core::arch::x86_64::_mm_storeu_si128(
                        block_bytes.as_mut_ptr().cast(),
                        read_block(&text_bytes[..text_length], start_offset),
                    );
                }
                for (byte_index, block_byte) in block_bytes.iter().enumerate() {
                    let expected_byte = text_bytes[..text_length]
                        .get(start_offset + byte_index)
                        .copied()
                        .unwrap_or(0);
                    assert_eq!(*block_byte, expected_byte);
                }
            }
        }
    }

    #[test]
    fn counts_the_bytes_of_a_set() {
        let byte_set = ByteSet::create_set(b"ab\xFF\0");
        assert_eq!(byte_set.count_start::<true>(b"ab\0\xFFc"), 4);
        assert_eq!(byte_set.count_start::<false>(b"xyz\xFE"), 4);
        assert_eq!(byte_set.count_start::<false>(b"xa"), 1);
    }
}
