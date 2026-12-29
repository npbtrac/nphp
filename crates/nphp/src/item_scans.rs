//! Loops over the places of an array that read what is in memory as it is
//! (epic 21, story 1), written once for both modes: a place is 16 bytes, 8
//! of them the value's number and one its type, and the array items of each
//! mode say which (`array_items.rs`). With AVX2, which nphp looks for when
//! it first needs it ([`has_fused_path`]), they work on two places at once;
//! without it, and for a few places, on one.

use core::arch::x86_64::*;

use crate::array_blocks::{ARRAY_ITEM_SIZE, HeldItems};
use crate::array_items::{FIRST_BLOCK_MARK, INTEGER_MARK, ItemValue, MARK_OFFSET};
use crate::value_rules::float_power::has_fused_path;

/// The fewest places worth the wider steps.
pub const FEWEST_WIDE_PLACES: usize = 12;
/// How many places are searched for a number in one step.
const SEARCHED_PLACES: usize = 16;
/// Whether the type of a whole number has all of its low bits set, which
/// only that of a reference has too; it is one bit otherwise, which only
/// no value at all has no other than.
const IS_TOP_MARK: bool = INTEGER_MARK == 3;
const _: () = assert!(if IS_TOP_MARK {
    FIRST_BLOCK_MARK == 5
} else {
    INTEGER_MARK == 4
});
/// How many places of whole numbers are added before the total is looked
/// at: with each number below 2^54 the total stays far below 2^63.
const TOTAL_PLACES: usize = 256;
/// What is added to a number to see whether it is one of -2^54 to 2^54:
/// the bits of [`LARGE_BITS`] are then 0.
const NUMBER_SHIFT: i64 = 1 << 54;
const LARGE_BITS: i64 = !((1 << 55) - 1);

/// Four numbers for two places: a type and a number for each.
#[inline(always)]
fn join_lanes(mark_lane: i64, number_lane: i64) -> [i64; 4] {
    if MARK_OFFSET == 0 {
        [mark_lane, number_lane, mark_lane, number_lane]
    } else {
        [number_lane, mark_lane, number_lane, mark_lane]
    }
}

#[inline(always)]
fn read_number(place_items: &[ItemValue], place_index: usize) -> Option<i64> {
    place_items[place_index].view_integer()
}

/// The first place that has the whole number, or that has no whole number
/// at all; how many places there are when none does.
/// In interpreter mode no place may have a reference.
#[inline(always)]
pub fn find_number_stop(place_items: &[ItemValue], wanted_number: i64) -> usize {
    if place_items.len() >= FEWEST_WIDE_PLACES && has_fused_path() {
        // Safety: the processor has AVX2.
        return unsafe { find_number_widely(place_items, wanted_number) };
    }
    find_number_singly(place_items, wanted_number, 0)
}

#[inline(always)]
fn find_number_singly(place_items: &[ItemValue], wanted_number: i64, first_place: usize) -> usize {
    let mut place_index = first_place;
    while place_index < place_items.len() {
        match read_number(place_items, place_index) {
            Some(item_number) if item_number != wanted_number => place_index += 1,
            _ => break,
        }
    }
    place_index
}

/// [`SEARCHED_PLACES`] places a step, the last ones once more when fewer
/// are left. A place with no element is passed over in a compiled program,
/// where that takes no test of its own.
///
/// # Safety
/// The processor has AVX2.
#[target_feature(enable = "avx2")]
#[inline(never)]
unsafe fn find_number_widely(place_items: &[ItemValue], wanted_number: i64) -> usize {
    let Some(last_start) = place_items.len().checked_sub(SEARCHED_PLACES) else {
        return find_number_singly(place_items, wanted_number, 0);
    };
    // Safety: each step reads places of the slice. The bytes of a place
    // that are neither its type nor its number are masked.
    unsafe {
        let load_lanes = |lane_items: [i64; 4]| _mm256_loadu_si256(lane_items.as_ptr().cast());
        let type_bits = load_lanes(join_lanes(0xFF, 0));
        let number_types = load_lanes(join_lanes(i64::from(INTEGER_MARK), 0));
        let number_lanes = load_lanes(join_lanes(0, -1));
        let wanted_lanes = _mm256_set1_epi64x(wanted_number);
        let mut place_index = 0;
        loop {
            let block_index = place_index.min(last_start);
            let block_start = place_items.as_ptr().add(block_index).cast::<__m256i>();
            let read_pair = |pair_index: usize| _mm256_loadu_si256(block_start.add(pair_index));
            let compare_pair =
                |pair_index: usize| _mm256_cmpeq_epi64(read_pair(pair_index), wanted_lanes);
            let mut joined_types = read_pair(0);
            let mut found_lanes = compare_pair(0);
            // Written out by the compiler: a step has no inner loop.
            for pair_index in 1..SEARCHED_PLACES / 2 {
                joined_types = join_types(joined_types, read_pair(pair_index));
                found_lanes = _mm256_or_si256(found_lanes, compare_pair(pair_index));
            }
            // Nothing is left when every type is that of a whole number
            // and no number is the wanted one: one test for both.
            let other_types =
                _mm256_xor_si256(_mm256_and_si256(joined_types, type_bits), number_types);
            let stop_lanes =
                _mm256_or_si256(other_types, _mm256_and_si256(found_lanes, number_lanes));
            if _mm256_testz_si256(stop_lanes, stop_lanes) == 0 {
                if _mm256_testz_si256(other_types, other_types) == 0 {
                    return find_number_singly(place_items, wanted_number, place_index);
                }
                // Which of them, with no jump for each: two bits a number.
                // The two places of a pair stand in the two halves.
                let join_pairs = |first_pair: usize| {
                    _mm256_packs_epi32(compare_pair(first_pair), compare_pair(first_pair + 1))
                };
                let find_bits = |first_pair: usize| {
                    let pair_bytes =
                        _mm256_packs_epi16(join_pairs(first_pair), join_pairs(first_pair + 2));
                    let half_bits = _mm256_movemask_epi8(pair_bytes) as u32;
                    // The lower two of each four are of what comes first.
                    let number_bits = if MARK_OFFSET == 0 {
                        half_bits >> 2
                    } else {
                        half_bits
                    } & 0x3333_3333;
                    (number_bits & 0xFFFF) | (number_bits >> 16 << 2)
                };
                let place_bits = find_bits(0) | (find_bits(4) << 16);
                return block_index + place_bits.trailing_zeros() as usize / 2;
            }
            place_index += SEARCHED_PLACES;
            if place_index >= place_items.len() {
                return place_items.len();
            }
        }
    }
}

/// How many of the first places have the whole number, and how many places
/// were looked at: all of them when each has a whole number. In
/// interpreter mode no place may have a reference.
#[inline(always)]
pub fn count_number(place_items: &[ItemValue], wanted_number: i64) -> (usize, usize) {
    if place_items.len() >= FEWEST_WIDE_PLACES && has_fused_path() {
        // Safety: the processor has AVX2.
        return unsafe { count_number_widely(place_items, wanted_number) };
    }
    count_number_singly(place_items, wanted_number, (0, 0))
}

#[inline(always)]
fn count_number_singly(
    place_items: &[ItemValue],
    wanted_number: i64,
    (mut found_count, first_place): (usize, usize),
) -> (usize, usize) {
    let mut place_index = first_place;
    while place_index < place_items.len()
        && let Some(item_number) = read_number(place_items, place_index)
    {
        found_count += usize::from(item_number == wanted_number);
        place_index += 1;
    }
    (found_count, place_index)
}

/// # Safety
/// The processor has AVX2.
#[target_feature(enable = "avx2")]
#[inline(never)]
unsafe fn count_number_widely(place_items: &[ItemValue], wanted_number: i64) -> (usize, usize) {
    let place_fours = place_items.as_chunks::<4>().0;
    // Safety: each step reads places of the slice. The bytes of a place
    // that are neither its type nor its number are not looked at.
    unsafe {
        let load_lanes = |lane_items: [i64; 4]| _mm256_loadu_si256(lane_items.as_ptr().cast());
        let type_bits = load_lanes(join_lanes(0xFF, 0));
        let number_types = load_lanes(join_lanes(i64::from(INTEGER_MARK), 0));
        let wanted_lanes = _mm256_set1_epi64x(wanted_number);
        let mut joined_types = number_types;
        let mut found_counts = _mm256_setzero_si256();
        for place_four in place_fours {
            let pair_start = place_four.as_ptr().cast::<__m256i>();
            let first_pair = _mm256_loadu_si256(pair_start);
            let last_pair = _mm256_loadu_si256(pair_start.add(1));
            joined_types = join_types(joined_types, join_types(first_pair, last_pair));
            // -1 where both are the same.
            let found_lanes = _mm256_add_epi64(
                _mm256_cmpeq_epi64(first_pair, wanted_lanes),
                _mm256_cmpeq_epi64(last_pair, wanted_lanes),
            );
            found_counts = _mm256_sub_epi64(found_counts, found_lanes);
        }
        let other_types = _mm256_xor_si256(_mm256_and_si256(joined_types, type_bits), number_types);
        if _mm256_testz_si256(other_types, other_types) == 0 {
            return (0, 0);
        }
        let mut count_lanes = [0_usize; 4];
        _mm256_storeu_si256(count_lanes.as_mut_ptr().cast(), found_counts);
        let number_lane = 1 - MARK_OFFSET / 8;
        let found_count = count_lanes[number_lane] + count_lanes[number_lane + 2];
        count_number_singly(
            place_items,
            wanted_number,
            (found_count, 4 * place_fours.len()),
        )
    }
}

/// Whether each place has the string whose block is at the address for it.
#[inline(always)]
pub fn has_text_blocks(
    place_items: &[ItemValue],
    text_addresses: impl Iterator<Item = u64>,
) -> bool {
    let differing_bits = place_items.iter().zip(text_addresses).fold(
        0,
        |differing_bits, (item_value, text_address)| {
            // Safety: the bytes of the value: its type, and the 8 that
            // are the address when it is a string. An empty one's may
            // be neither written nor read: no item is.
            let (item_mark, item_word) = unsafe {
                let item_start = &raw const *item_value as *const u8;
                (
                    *item_start.add(MARK_OFFSET),
                    *(item_start.add(8 - MARK_OFFSET) as *const u64),
                )
            };
            differing_bits | (item_word ^ text_address) | u64::from(item_mark ^ FIRST_BLOCK_MARK)
        },
    );
    differing_bits == 0
}

/// What the types of two places have in common, or together, so that only
/// that of whole numbers, and one that is equal to no number, gives the
/// type of whole numbers for many.
///
/// # Safety
/// The processor has AVX2.
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn join_types(first_types: __m256i, other_types: __m256i) -> __m256i {
    if IS_TOP_MARK {
        _mm256_and_si256(first_types, other_types)
    } else {
        _mm256_or_si256(first_types, other_types)
    }
}

/// The total of the first places, as many as are given back with it: all of
/// them when each is a whole number and the total stays one.
#[inline(always)]
pub fn add_numbers(place_items: &[ItemValue]) -> (usize, i64) {
    if place_items.len() >= FEWEST_WIDE_PLACES && has_fused_path() {
        // Safety: the processor has AVX2.
        return unsafe { add_numbers_widely(place_items) };
    }
    add_numbers_singly(place_items, 0, 0)
}

#[inline(always)]
fn add_numbers_singly(
    place_items: &[ItemValue],
    first_place: usize,
    first_total: i64,
) -> (usize, i64) {
    let (mut place_index, mut whole_total) = (first_place, first_total);
    while place_index < place_items.len() {
        let next_total = read_number(place_items, place_index)
            .and_then(|item_number| whole_total.checked_add(item_number));
        let Some(next_total) = next_total else {
            break;
        };
        whole_total = next_total;
        place_index += 1;
    }
    (place_index, whole_total)
}

/// # Safety
/// The processor has AVX2.
#[target_feature(enable = "avx2")]
#[inline(never)]
unsafe fn add_numbers_widely(place_items: &[ItemValue]) -> (usize, i64) {
    // Safety: each step reads places of the slice. The bytes of a place
    // that are neither its type nor its number are only added to each
    // other, and masked where a bit is looked at.
    unsafe {
        let load_lanes = |lane_items: [i64; 4]| _mm256_loadu_si256(lane_items.as_ptr().cast());
        let integer_marks = load_lanes(join_lanes(i64::from(INTEGER_MARK), 0));
        let number_shift = load_lanes(join_lanes(0, NUMBER_SHIFT));
        let refused_bits = load_lanes(join_lanes(0xFF, LARGE_BITS));
        let (mut place_index, mut whole_total) = (0, 0_i64);
        // 0 for the type of a whole number.
        let check_pair =
            |lane_pair| _mm256_add_epi64(_mm256_xor_si256(lane_pair, integer_marks), number_shift);
        let join_totals = |pair_totals: __m256i| {
            let mut total_lanes = [0_i64; 4];
            _mm256_storeu_si256(total_lanes.as_mut_ptr().cast(), pair_totals);
            let number_lane = 1 - MARK_OFFSET / 8;
            total_lanes[number_lane].wrapping_add(total_lanes[number_lane + 2])
        };
        while place_index + 4 < place_items.len() {
            let step_count = (place_items.len() - 1 - place_index).min(TOTAL_PLACES) / 4;
            let place_start = place_items.as_ptr().add(place_index).cast::<__m256i>();
            let (mut first_totals, mut other_totals) =
                (_mm256_setzero_si256(), _mm256_setzero_si256());
            let mut seen_bits = _mm256_setzero_si256();
            for step_index in 0..step_count {
                let first_pair = _mm256_loadu_si256(place_start.add(2 * step_index));
                let other_pair = _mm256_loadu_si256(place_start.add(2 * step_index + 1));
                first_totals = _mm256_add_epi64(first_totals, first_pair);
                other_totals = _mm256_add_epi64(other_totals, other_pair);
                seen_bits = _mm256_or_si256(
                    seen_bits,
                    _mm256_or_si256(check_pair(first_pair), check_pair(other_pair)),
                );
            }
            let added_total = join_totals(_mm256_add_epi64(first_totals, other_totals));
            let next_total = whole_total.checked_add(added_total);
            match next_total {
                Some(next_total) if _mm256_testz_si256(seen_bits, refused_bits) != 0 => {
                    whole_total = next_total;
                }
                _ => return add_numbers_singly(place_items, place_index, whole_total),
            }
            place_index += 4 * step_count;
        }
        // One to four are left, in one step however many they are: the
        // last four places, of which those added before count as 0.
        if let Some(last_index) = place_items.len().checked_sub(4) {
            /// The lanes of four places that count, from twice the number
            /// of those that don't on.
            const COUNTED_LANES: [i64; 14] = [0, 0, 0, 0, 0, 0, -1, -1, -1, -1, -1, -1, -1, -1];
            let last_start = place_items.as_ptr().add(last_index).cast::<__m256i>();
            let pick_pair = |pair_index: usize| {
                let lane_mask = _mm256_loadu_si256(
                    COUNTED_LANES
                        .as_ptr()
                        .add(6 - 2 * (place_index - last_index) + 4 * pair_index)
                        .cast(),
                );
                let lane_pair = _mm256_loadu_si256(last_start.add(pair_index));
                _mm256_blendv_epi8(integer_marks, lane_pair, lane_mask)
            };
            let (first_pair, other_pair) = (pick_pair(0), pick_pair(1));
            let added_total = join_totals(_mm256_add_epi64(first_pair, other_pair));
            let seen_bits = _mm256_or_si256(check_pair(first_pair), check_pair(other_pair));
            if let Some(next_total) = whole_total.checked_add(added_total)
                && _mm256_testz_si256(seen_bits, refused_bits) != 0
            {
                return (place_items.len(), next_total);
            }
        }
        add_numbers_singly(place_items, place_index, whole_total)
    }
}

/// The least of the places' numbers, or the greatest; `None` when there is
/// no place, or one with no whole number.
#[inline(always)]
pub fn find_end_number(place_items: &[ItemValue], takes_least: bool) -> Option<i64> {
    if place_items.len() >= FEWEST_WIDE_PLACES && has_fused_path() {
        // Safety: the processor has AVX2.
        return unsafe {
            if takes_least {
                find_end_widely::<true>(place_items)
            } else {
                find_end_widely::<false>(place_items)
            }
        };
    }
    find_end_singly(place_items, takes_least)
}

/// [`find_end_number`], eight places a step.
///
/// # Safety
/// The processor has AVX2.
#[target_feature(enable = "avx2")]
#[inline(never)]
unsafe fn find_end_widely<const TAKES_LEAST: bool>(place_items: &[ItemValue]) -> Option<i64> {
    let (place_eights, last_places) = place_items.as_chunks::<8>();
    // Safety: each step reads places of the slice. The bytes of a place
    // that are neither its type nor its number are masked; a type is
    // compared as a number is, and what comes of that is not read.
    unsafe {
        let load_lanes = |lane_items: [i64; 4]| _mm256_loadu_si256(lane_items.as_ptr().cast());
        let type_bits = load_lanes(join_lanes(0xFF, 0));
        let number_types = load_lanes(join_lanes(i64::from(INTEGER_MARK), 0));
        let pick_end = |end_lanes, pair_lanes| {
            let greater_lanes = _mm256_cmpgt_epi64(end_lanes, pair_lanes);
            if TAKES_LEAST {
                _mm256_blendv_epi8(end_lanes, pair_lanes, greater_lanes)
            } else {
                _mm256_blendv_epi8(pair_lanes, end_lanes, greater_lanes)
            }
        };
        let first_pair = _mm256_loadu_si256(place_items.as_ptr().cast());
        let mut end_lanes = [first_pair; 4];
        let mut other_types = _mm256_setzero_si256();
        for place_eight in place_eights {
            let pair_start = place_eight.as_ptr().cast::<__m256i>();
            for (pair_index, end_pair) in end_lanes.iter_mut().enumerate() {
                let pair_lanes = _mm256_loadu_si256(pair_start.add(pair_index));
                *end_pair = pick_end(*end_pair, pair_lanes);
                other_types =
                    _mm256_or_si256(other_types, _mm256_xor_si256(pair_lanes, number_types));
            }
        }
        if _mm256_testz_si256(other_types, type_bits) == 0 {
            return None;
        }
        let joined_lanes = pick_end(
            pick_end(end_lanes[0], end_lanes[1]),
            pick_end(end_lanes[2], end_lanes[3]),
        );
        let mut end_numbers = [0_i64; 4];
        _mm256_storeu_si256(end_numbers.as_mut_ptr().cast(), joined_lanes);
        let first_lane = usize::from(MARK_OFFSET == 0);
        let pick_number = |first_number: i64, other_number: i64| {
            if TAKES_LEAST {
                first_number.min(other_number)
            } else {
                first_number.max(other_number)
            }
        };
        let mut end_number = pick_number(end_numbers[first_lane], end_numbers[first_lane + 2]);
        for item_value in last_places {
            end_number = pick_number(end_number, item_value.view_integer()?);
        }
        Some(end_number)
    }
}

#[inline(always)]
fn find_end_singly(place_items: &[ItemValue], takes_least: bool) -> Option<i64> {
    let first_number = place_items.first()?.view_integer()?;
    // A number and its opposite less one are in the other order.
    let order_bits = if takes_least { 0 } else { -1 };
    let mut end_numbers = [first_number ^ order_bits; 4];
    let (place_fours, last_places) = place_items.as_chunks::<4>();
    for place_four in place_fours {
        let mut is_whole = true;
        for (end_number, item_value) in end_numbers.iter_mut().zip(place_four) {
            let item_number = item_value.view_integer();
            is_whole &= item_number.is_some();
            let ordered_number = item_value.read_number_bits() ^ order_bits;
            *end_number = core::hint::select_unpredictable(
                ordered_number < *end_number,
                ordered_number,
                *end_number,
            );
        }
        if !is_whole {
            return None;
        }
    }
    let mut end_number = end_numbers.into_iter().min()?;
    for item_value in last_places {
        end_number = end_number.min(item_value.view_integer()? ^ order_bits);
    }
    Some(end_number ^ order_bits)
}

/// All the bits that are set in some of the places, when each has a whole
/// number.
#[inline(always)]
pub fn join_number_bits(place_items: &[ItemValue]) -> Option<u64> {
    if place_items.len() >= FEWEST_WIDE_PLACES && has_fused_path() {
        // Safety: the processor has AVX2.
        return unsafe { join_bits_widely(place_items) };
    }
    place_items.iter().try_fold(0, |set_bits, item_value| {
        Some(set_bits | item_value.view_integer()? as u64)
    })
}

/// # Safety
/// The processor has AVX2.
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn join_bits_widely(place_items: &[ItemValue]) -> Option<u64> {
    let mut set_bits = _mm256_setzero_si256();
    let mut other_marks = _mm256_setzero_si256();
    let wanted_marks = _mm256_set1_epi64x(i64::from(INTEGER_MARK));
    let (item_steps, last_items) = place_items.as_chunks::<4>();
    for step_items in item_steps {
        // Safety: 64 bytes, two of each half of a value a lane.
        let (first_items, other_items) = unsafe {
            (
                _mm256_loadu_si256(step_items.as_ptr().cast()),
                _mm256_loadu_si256(step_items.as_ptr().add(2).cast()),
            )
        };
        let first_halves = _mm256_unpacklo_epi64(first_items, other_items);
        let last_halves = _mm256_unpackhi_epi64(first_items, other_items);
        let (item_marks, item_numbers) = if MARK_OFFSET == 0 {
            (first_halves, last_halves)
        } else {
            (last_halves, first_halves)
        };
        set_bits = _mm256_or_si256(set_bits, item_numbers);
        let other_mark = _mm256_xor_si256(item_marks, wanted_marks);
        other_marks = _mm256_or_si256(other_marks, other_mark);
    }
    if _mm256_testz_si256(other_marks, _mm256_set1_epi64x(0xFF)) == 0 {
        return None;
    }
    let mut bit_lanes = [0_u64; 4];
    // Safety: as many bytes.
    unsafe { _mm256_storeu_si256(bit_lanes.as_mut_ptr().cast(), set_bits) };
    let first_bits = bit_lanes[0] | bit_lanes[1] | bit_lanes[2] | bit_lanes[3];
    last_items
        .iter()
        .try_fold(first_bits, |set_bits, item_value| {
            Some(set_bits | item_value.view_integer()? as u64)
        })
}

/// Whether a place has a string or an array.
#[inline(always)]
pub fn has_block_items(place_items: &[ItemValue]) -> bool {
    if place_items.len() >= FEWEST_WIDE_PLACES && has_fused_path() {
        // Safety: the processor has AVX2.
        return unsafe { find_mark_widely(place_items) } >= FIRST_BLOCK_MARK;
    }
    place_items.iter().any(ItemValue::is_block)
}

/// The greatest of the places' types: [`FIRST_BLOCK_MARK`] when one is a
/// string and none is an array, less when there is neither.
#[inline(always)]
pub fn find_most_mark(place_items: &[ItemValue]) -> u8 {
    if place_items.len() >= FEWEST_WIDE_PLACES && has_fused_path() {
        // Safety: the processor has AVX2.
        return unsafe { find_mark_widely(place_items) };
    }
    join_marks(0, place_items)
}

#[inline(always)]
fn join_marks(first_mark: u8, place_items: &[ItemValue]) -> u8 {
    // Safety: every processor nphp runs on has these steps; each reads a
    // place of the slice, and only the byte of its type is looked at.
    unsafe {
        let mut most_marks = _mm_setzero_si128();
        for item_value in place_items {
            let item_bytes = _mm_loadu_si128((&raw const *item_value).cast());
            most_marks = _mm_max_epu8(most_marks, item_bytes);
        }
        let mark_word = if MARK_OFFSET == 0 {
            _mm_cvtsi128_si32(most_marks)
        } else {
            _mm_extract_epi16::<{ MARK_OFFSET as i32 / 2 }>(most_marks)
        };
        first_mark.max(mark_word as u8)
    }
}

/// # Safety
/// The processor has AVX2.
#[target_feature(enable = "avx2")]
#[inline(never)]
unsafe fn find_mark_widely(place_items: &[ItemValue]) -> u8 {
    let place_eights = place_items.as_chunks::<8>().0;
    let last_index = place_items.len().saturating_sub(8);
    // Safety: each step reads places of the slice; only the bytes of the
    // types are looked at.
    unsafe {
        let join_eight = |place_eight: *const ItemValue| {
            let load_pair = |pair_index: usize| {
                _mm256_loadu_si256(place_eight.cast::<__m256i>().add(pair_index))
            };
            let first_marks = _mm256_max_epu8(load_pair(0), load_pair(1));
            let last_marks = _mm256_max_epu8(load_pair(2), load_pair(3));
            _mm256_max_epu8(first_marks, last_marks)
        };
        if place_eights.is_empty() {
            return join_marks(0, place_items);
        }
        // The last eight on their own, some of them once more: the steps
        // are as many for 17 places as for 24.
        let mut most_marks = join_eight(place_items.as_ptr().add(last_index));
        for place_eight in &place_eights[..last_index.div_ceil(8)] {
            most_marks = _mm256_max_epu8(most_marks, join_eight(place_eight.as_ptr()));
        }
        let mut mark_lanes = [0_u8; 32];
        _mm256_storeu_si256(mark_lanes.as_mut_ptr().cast(), most_marks);
        mark_lanes[MARK_OFFSET].max(mark_lanes[MARK_OFFSET + ARRAY_ITEM_SIZE])
    }
}

/// [`copy_item_bytes`] of eight values at least, eight a step, and the
/// greatest of their types ([`find_most_mark`]).
///
/// # Safety
/// As its own; the processor has AVX2.
#[target_feature(enable = "avx2")]
#[inline(never)]
unsafe fn copy_items_widely(place_items: &[ItemValue], target_start: *mut ItemValue) -> u8 {
    let last_index = place_items.len() - 8;
    // Safety: the caller's promise; each step is inside the places.
    unsafe {
        let copy_eight = |first_index: usize| {
            let item_start = place_items.as_ptr().add(first_index).cast::<__m256i>();
            let target_start = target_start.add(first_index).cast::<__m256i>();
            let copy_pair = |pair_index: usize| {
                let item_pair = _mm256_loadu_si256(item_start.add(pair_index));
                _mm256_storeu_si256(target_start.add(pair_index), item_pair);
                item_pair
            };
            let first_marks = _mm256_max_epu8(copy_pair(0), copy_pair(1));
            let last_marks = _mm256_max_epu8(copy_pair(2), copy_pair(3));
            _mm256_max_epu8(first_marks, last_marks)
        };
        // The last eight on their own, as in [`find_mark_widely`].
        let mut most_marks = copy_eight(last_index);
        let mut first_index = 0;
        while first_index < last_index {
            most_marks = _mm256_max_epu8(most_marks, copy_eight(first_index));
            first_index += 8;
        }
        let pair_marks = _mm_max_epu8(
            _mm256_castsi256_si128(most_marks),
            _mm256_extracti128_si256::<1>(most_marks),
        );
        _mm_extract_epi8::<{ MARK_OFFSET as i32 }>(pair_marks) as u8
    }
}

/// Writes `item_count` values, [`FEWEST_WIDE_PLACES`] at least, over as many
/// a block still has, eight a step: each step first looks whether one of
/// the eight it writes over is to be let go of. The new ones are copies of
/// those from `new_items.0` on, or that very value again and again, its
/// number `new_items.1` more each time (`IS_RUN`). The greatest type of
/// those that are copied ([`find_most_mark`]).
///
/// # Safety
/// The values of the first `item_count` places at `target_start` are those
/// of `held_items`, and there are as many to copy; the processor has AVX2.
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn write_over_widely<const IS_RUN: bool>(
    (first_item, number_step): (*const ItemValue, i64),
    item_count: usize,
    target_start: *mut ItemValue,
    held_items: &mut HeldItems,
) -> u8 {
    let last_index = item_count - 8;
    // Safety: the caller's promise; each step is inside the places.
    unsafe {
        let load_lanes = |lane_items: [i64; 4]| _mm256_loadu_si256(lane_items.as_ptr().cast());
        let step_lanes = load_lanes(join_lanes(0, number_step));
        let first_pair = if IS_RUN {
            let item_lanes = _mm256_broadcastsi128_si256(_mm_loadu_si128(first_item.cast()));
            let [.., third_lane, last_lane] = join_lanes(0, number_step);
            _mm256_add_epi64(item_lanes, load_lanes([0, 0, third_lane, last_lane]))
        } else {
            _mm256_setzero_si256()
        };
        // What is left of a type that is a block's, and of no other.
        let flat_marks = load_lanes(join_lanes(i64::from(FIRST_BLOCK_MARK - 1), 0));
        let type_bits = load_lanes(join_lanes(0xFF, 0));
        let has_blocks = |first_index: usize| {
            let held_start = target_start.add(first_index).cast::<__m256i>();
            let load_pair = |pair_index: usize| _mm256_loadu_si256(held_start.add(pair_index));
            let first_marks = _mm256_max_epu8(load_pair(0), load_pair(1));
            let last_marks = _mm256_max_epu8(load_pair(2), load_pair(3));
            let block_marks =
                _mm256_subs_epu8(_mm256_max_epu8(first_marks, last_marks), flat_marks);
            _mm256_testz_si256(block_marks, type_bits) == 0
        };
        // The first pair of the eight from a place on, of a run: the numbers
        // of its steps are 0 or 1.
        let find_pair = |first_index: usize| {
            let index_lanes = _mm256_set1_epi64x(first_index as i64);
            _mm256_add_epi64(first_pair, _mm256_mul_epu32(index_lanes, step_lanes))
        };
        let two_steps = _mm256_add_epi64(step_lanes, step_lanes);
        let write_eight = |first_index: usize, mut run_pair: __m256i| {
            let mut write_pair = |pair_index: usize| {
                let item_index = first_index + 2 * pair_index;
                let item_pair = if IS_RUN {
                    let item_pair = run_pair;
                    run_pair = _mm256_add_epi64(run_pair, two_steps);
                    item_pair
                } else {
                    _mm256_loadu_si256(first_item.add(item_index).cast())
                };
                _mm256_storeu_si256(target_start.add(item_index).cast(), item_pair);
                item_pair
            };
            let first_marks = _mm256_max_epu8(write_pair(0), write_pair(1));
            let last_marks = _mm256_max_epu8(write_pair(2), write_pair(3));
            (_mm256_max_epu8(first_marks, last_marks), run_pair)
        };
        // The last eight on their own, as in [`find_mark_widely`]: looked
        // at before any is written over, and written once all are.
        if has_blocks(last_index) {
            held_items.release_places(target_start.add(last_index), 8);
        }
        let mut most_marks = _mm256_setzero_si256();
        let mut run_pair = first_pair;
        let mut first_index = 0;
        while first_index < last_index {
            if has_blocks(first_index) {
                held_items.release_places(target_start.add(first_index), 8);
            }
            let written_marks;
            (written_marks, run_pair) = write_eight(first_index, run_pair);
            most_marks = _mm256_max_epu8(most_marks, written_marks);
            first_index += 8;
        }
        let (written_marks, _) = write_eight(last_index, find_pair(last_index));
        most_marks = _mm256_max_epu8(most_marks, written_marks);
        let pair_marks = _mm_max_epu8(
            _mm256_castsi256_si128(most_marks),
            _mm256_extracti128_si256::<1>(most_marks),
        );
        _mm_extract_epi8::<{ MARK_OFFSET as i32 }>(pair_marks) as u8
    }
}

/// [`write_over_widely`] of copies.
///
/// # Safety
/// As its own.
#[allow(dead_code)]
#[target_feature(enable = "avx2")]
#[inline(never)]
pub unsafe fn copy_items_over(
    place_items: &[ItemValue],
    target_start: *mut ItemValue,
    held_items: &mut HeldItems,
) -> u8 {
    // Safety: the caller's promise.
    unsafe {
        write_over_widely::<false>(
            (place_items.as_ptr(), 0),
            place_items.len(),
            target_start,
            held_items,
        )
    }
}

/// [`write_over_widely`] of one value with no block, or of whole numbers
/// from that one on, each `number_step` more, which is 0 or 1.
///
/// # Safety
/// As its own.
#[allow(dead_code)]
#[target_feature(enable = "avx2")]
#[inline(never)]
pub unsafe fn write_run_over(
    (item_value, number_step): (&ItemValue, i64),
    item_count: usize,
    target_start: *mut ItemValue,
    held_items: &mut HeldItems,
) {
    // Safety: the caller's promise.
    unsafe {
        write_over_widely::<true>(
            (item_value, number_step),
            item_count,
            target_start,
            held_items,
        );
    }
}

/// [`copy_item_bytes`], and whether one of the values is a string, an array
/// or another block, whose uses are the caller's to count.
///
/// # Safety
/// As its own.
#[allow(dead_code)]
#[inline(always)]
pub unsafe fn copy_marked_items(place_items: &[ItemValue], target_start: *mut ItemValue) -> bool {
    // Safety: the caller's promise.
    unsafe {
        if place_items.len() >= 8 && has_fused_path() {
            return copy_items_widely(place_items, target_start) >= FIRST_BLOCK_MARK;
        }
        copy_item_bytes(place_items, target_start);
    }
    join_marks(0, place_items) >= FIRST_BLOCK_MARK
}

/// Writes `place_count` whole numbers from `first_number` on, each
/// `number_step` more than the one before, in places that have no value.
///
/// # Safety
/// `place_start` has room for them.
#[inline(always)]
pub unsafe fn write_number_run(
    place_start: *mut ItemValue,
    place_count: usize,
    first_number: i64,
    number_step: i64,
) {
    // Safety: the caller's promise.
    unsafe {
        write_item_run(
            place_start,
            place_count,
            (INTEGER_MARK, first_number, number_step),
            ItemValue::create_integer,
        );
    }
}

/// Writes `place_count` values in places that have none: those of
/// `create_item` for the numbers from `first_number` on, each `number_step`
/// more than the one before. Its values have the type `item_mark` and the
/// number as their 8 bytes.
///
/// # Safety
/// `place_start` has room for them.
#[inline(always)]
pub unsafe fn write_item_run(
    place_start: *mut ItemValue,
    place_count: usize,
    (item_mark, first_number, number_step): (u8, i64, i64),
    create_item: impl Fn(i64) -> ItemValue,
) {
    let mut place_index = 0;
    if place_count >= FEWEST_WIDE_PLACES && has_fused_path() {
        place_index = place_count / 4 * 4;
        // Safety: the processor has AVX2; the places are the caller's.
        unsafe {
            write_run_widely(
                place_start,
                place_index,
                (item_mark, first_number, number_step),
            );
        }
    }
    let mut item_number = first_number.wrapping_add(number_step.wrapping_mul(place_index as i64));
    while place_index < place_count {
        // Safety: as above.
        unsafe {
            place_start.add(place_index).write(create_item(item_number));
        }
        item_number = item_number.wrapping_add(number_step);
        place_index += 1;
    }
}

/// The same with the type of each value given.
///
/// # Safety
/// As [`write_item_run`]'s, with AVX2; `place_count` is a whole number of
/// times 4.
#[target_feature(enable = "avx2")]
#[inline(never)]
unsafe fn write_run_widely(
    place_start: *mut ItemValue,
    place_count: usize,
    (item_mark, first_number, number_step): (u8, i64, i64),
) {
    // Safety: the caller's promise.
    unsafe {
        let load_lanes = |lane_items: [i64; 4]| _mm256_loadu_si256(lane_items.as_ptr().cast());
        let mark_lane = i64::from(item_mark);
        let create_pair = |pair_number: i64| {
            let [first_lane, second_lane, ..] = join_lanes(mark_lane, pair_number);
            let [.., third_lane, last_lane] =
                join_lanes(mark_lane, pair_number.wrapping_add(number_step));
            load_lanes([first_lane, second_lane, third_lane, last_lane])
        };
        let mut first_pair = create_pair(first_number);
        let mut other_pair = create_pair(first_number.wrapping_add(number_step.wrapping_mul(2)));
        let pair_step = load_lanes(join_lanes(0, number_step.wrapping_mul(4)));
        let pair_start = place_start.cast::<__m256i>();
        for step_index in 0..place_count / 4 {
            _mm256_storeu_si256(pair_start.add(2 * step_index), first_pair);
            _mm256_storeu_si256(pair_start.add(2 * step_index + 1), other_pair);
            first_pair = _mm256_add_epi64(first_pair, pair_step);
            other_pair = _mm256_add_epi64(other_pair, pair_step);
        }
    }
}

/// Copies values with no block of their own, which are their bytes.
///
/// # Safety
/// There is room for them at `target_start`, in an array of its own.
#[allow(dead_code)]
#[inline(always)]
pub unsafe fn copy_item_bytes(place_items: &[ItemValue], target_start: *mut ItemValue) {
    let item_start = place_items.as_ptr();
    let pair_end = place_items.len() & !1;
    let mut place_index = 0;
    // Safety: the caller's promise; every processor nphp runs on has these
    // steps, and two at a time are inside the places.
    unsafe {
        while place_index < pair_end {
            let first_item = _mm_loadu_si128(item_start.add(place_index).cast());
            let second_item = _mm_loadu_si128(item_start.add(place_index + 1).cast());
            _mm_storeu_si128(target_start.add(place_index).cast(), first_item);
            _mm_storeu_si128(target_start.add(place_index + 1).cast(), second_item);
            place_index += 2;
        }
        if place_index < place_items.len() {
            let last_item = _mm_loadu_si128(item_start.add(place_index).cast());
            _mm_storeu_si128(target_start.add(place_index).cast(), last_item);
        }
    }
}

/// Moves values to places of the same array, over those they leave and
/// others that hold nothing: two at a time, and from the end that isn't
/// written over.
///
/// # Safety
/// The places are the caller's, and those left are not read again.
#[allow(dead_code)]
#[inline(always)]
pub unsafe fn move_item_bytes(
    first_place: *const ItemValue,
    target_start: *mut ItemValue,
    item_count: usize,
) {
    // Safety: the caller's promise; every processor nphp runs on has these
    // steps. Two are read before they are written.
    unsafe {
        let read_place = |place_index: usize| _mm_loadu_si128(first_place.add(place_index).cast());
        let write_place = |place_index: usize, item_bytes: __m128i| {
            _mm_storeu_si128(target_start.add(place_index).cast(), item_bytes);
        };
        if target_start.cast_const() <= first_place {
            let mut place_index = 0;
            while place_index + 2 <= item_count {
                let (first_item, second_item) =
                    (read_place(place_index), read_place(place_index + 1));
                write_place(place_index, first_item);
                write_place(place_index + 1, second_item);
                place_index += 2;
            }
            if place_index < item_count {
                write_place(place_index, read_place(place_index));
            }
        } else {
            let mut place_end = item_count;
            while place_end >= 2 {
                let (first_item, second_item) =
                    (read_place(place_end - 2), read_place(place_end - 1));
                write_place(place_end - 2, first_item);
                write_place(place_end - 1, second_item);
                place_end -= 2;
            }
            if place_end == 1 {
                write_place(0, read_place(0));
            }
        }
    }
}

#[cfg(test)]
mod item_scan_tests {
    use super::*;

    fn create_items(item_numbers: impl Iterator<Item = i64>) -> Vec<ItemValue> {
        item_numbers.map(ItemValue::create_integer).collect()
    }

    /// Each loop gives what one place after the other gives, whatever the
    /// count of places and wherever the number or another value is.
    #[test]
    fn scans_like_one_place_at_a_time() {
        for place_count in 0..56 {
            let number_items = create_items((0..place_count as i64).map(|number| number * 3 - 20));
            assert_eq!(find_number_stop(&number_items, 1), place_count.min(7));
            assert_eq!(find_number_stop(&number_items, 2), place_count);
            let number_total = number_items
                .iter()
                .filter_map(ItemValue::view_integer)
                .sum();
            assert_eq!(add_numbers(&number_items), (place_count, number_total));
            assert!(!has_block_items(&number_items));
            for takes_least in [true, false] {
                let mut number_list = number_items.iter().filter_map(ItemValue::view_integer);
                let end_number = if takes_least {
                    number_list.next()
                } else {
                    number_list.next_back()
                };
                assert_eq!(find_end_number(&number_items, takes_least), end_number);
            }
            for other_place in 0..place_count {
                let mut mixed_items = number_items.clone();
                mixed_items[other_place] = ItemValue::create_boolean(true);
                assert_eq!(find_number_stop(&mixed_items, 2), other_place);
                // An array is equal to no number: it may be passed over.
                mixed_items[other_place] = ItemValue::create_filled(3, |_| 3).expect("room");
                let array_stop = find_number_stop(&mixed_items, 2);
                assert!(array_stop == other_place || array_stop == place_count);
                assert!(add_numbers(&mixed_items).0 <= other_place);
                assert_eq!(find_end_number(&mixed_items, true), None);
                assert!(has_block_items(&mixed_items));
                mixed_items[other_place] = ItemValue::create_integer(i64::MAX);
                assert_eq!(find_number_stop(&mixed_items, i64::MAX), other_place);
                assert_eq!(find_end_number(&mixed_items, false), Some(i64::MAX));
                let (added_count, added_total) = add_numbers(&mixed_items);
                let checked_total = mixed_items[..added_count]
                    .iter()
                    .filter_map(ItemValue::view_integer)
                    .try_fold(0_i64, i64::checked_add);
                assert_eq!(checked_total, Some(added_total));
            }
        }
    }

    #[test]
    fn writes_runs_of_numbers() {
        for place_count in 0..40 {
            for (first_number, number_step) in [(0, 1), (-5, -3), (i64::MAX - 7, 1 << 60)] {
                let mut written_items = create_items((0..place_count).map(|_| 0));
                // Safety: the vector has as many places.
                unsafe {
                    write_number_run(
                        written_items.as_mut_ptr(),
                        written_items.len(),
                        first_number,
                        number_step,
                    );
                }
                for (place_index, item_value) in written_items.iter().enumerate() {
                    assert_eq!(
                        item_value.view_integer(),
                        Some(
                            first_number.wrapping_add(number_step.wrapping_mul(place_index as i64))
                        )
                    );
                }
            }
        }
    }
}
