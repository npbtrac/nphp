//! Loops over the places of an array that read what is in memory as it is
//! (epic 21, story 1), written once for both modes: a place is 16 bytes, 8
//! of them the value's number and one its type, and the array items of each
//! mode say which (`array_items.rs`). With AVX2, which nphp looks for when
//! it first needs it ([`has_fused_path`]), they work on two places at once;
//! without it, and for a few places, on one.

use core::arch::x86_64::*;

use crate::array_blocks::ARRAY_ITEM_SIZE;
use crate::array_items::{FIRST_BLOCK_MARK, INTEGER_MARK, ItemValue, MARK_OFFSET};
use crate::value_rules::float_power::has_fused_path;

/// The fewest places worth the wider steps.
const FEWEST_WIDE_PLACES: usize = 12;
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

/// # Safety
/// The processor has AVX2.
#[target_feature(enable = "avx2")]
#[inline(never)]
unsafe fn find_number_widely(place_items: &[ItemValue], wanted_number: i64) -> usize {
    // Safety: each step reads places of the slice. The bytes of a place
    // that are neither its type nor its number are masked.
    unsafe {
        let load_lanes = |lane_items: [i64; 4]| _mm256_loadu_si256(lane_items.as_ptr().cast());
        let used_bits = load_lanes(join_lanes(0xFF, -1));
        let wanted_lanes = load_lanes(join_lanes(i64::from(INTEGER_MARK), wanted_number));
        // Which bits of the mask below are of the numbers.
        let number_bits = if MARK_OFFSET == 0 { 0b1010 } else { 0b0101 };
        let mut place_start = place_items.as_ptr().cast::<__m256i>();
        let mut place_index = 0;
        while place_index + 8 <= place_items.len() {
            let compare_pair = |pair_index: usize| {
                _mm256_cmpeq_epi64(
                    _mm256_and_si256(_mm256_loadu_si256(place_start.add(pair_index)), used_bits),
                    wanted_lanes,
                )
            };
            let (first_pair, second_pair) = (compare_pair(0), compare_pair(1));
            let (third_pair, last_pair) = (compare_pair(2), compare_pair(3));
            // Every type is that of a whole number, and no number is the
            // wanted one.
            let all_lanes = _mm256_and_si256(
                _mm256_and_si256(first_pair, second_pair),
                _mm256_and_si256(third_pair, last_pair),
            );
            let any_lanes = _mm256_or_si256(
                _mm256_or_si256(first_pair, second_pair),
                _mm256_or_si256(third_pair, last_pair),
            );
            let all_bits = _mm256_movemask_pd(_mm256_castsi256_pd(all_lanes));
            let any_bits = _mm256_movemask_pd(_mm256_castsi256_pd(any_lanes));
            if (all_bits | number_bits) & !(any_bits & number_bits) != 0b1111 {
                break;
            }
            place_index += 8;
            place_start = place_start.add(4);
        }
        find_number_singly(place_items, wanted_number, place_index)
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
        while place_index + 4 <= place_items.len() {
            let step_count = (place_items.len() - place_index).min(TOTAL_PLACES) / 4;
            let place_start = place_items.as_ptr().add(place_index).cast::<__m256i>();
            let (mut first_totals, mut other_totals) =
                (_mm256_setzero_si256(), _mm256_setzero_si256());
            let mut seen_bits = _mm256_setzero_si256();
            for step_index in 0..step_count {
                let first_pair = _mm256_loadu_si256(place_start.add(2 * step_index));
                let other_pair = _mm256_loadu_si256(place_start.add(2 * step_index + 1));
                first_totals = _mm256_add_epi64(first_totals, first_pair);
                other_totals = _mm256_add_epi64(other_totals, other_pair);
                // 0 for the type of a whole number.
                let check_pair = |lane_pair| {
                    _mm256_add_epi64(_mm256_xor_si256(lane_pair, integer_marks), number_shift)
                };
                seen_bits = _mm256_or_si256(
                    seen_bits,
                    _mm256_or_si256(check_pair(first_pair), check_pair(other_pair)),
                );
            }
            let mut total_lanes = [0_i64; 4];
            _mm256_storeu_si256(
                total_lanes.as_mut_ptr().cast(),
                _mm256_add_epi64(first_totals, other_totals),
            );
            let added_total = if MARK_OFFSET == 0 {
                total_lanes[1].wrapping_add(total_lanes[3])
            } else {
                total_lanes[0].wrapping_add(total_lanes[2])
            };
            let next_total = whole_total.checked_add(added_total);
            match next_total {
                Some(next_total) if _mm256_testz_si256(seen_bits, refused_bits) != 0 => {
                    whole_total = next_total;
                }
                _ => break,
            }
            place_index += 4 * step_count;
        }
        add_numbers_singly(place_items, place_index, whole_total)
    }
}

/// The least of the places' numbers, or the greatest; `None` when there is
/// no place, or one with no whole number.
#[inline(always)]
pub fn find_end_number(place_items: &[ItemValue], takes_least: bool) -> Option<i64> {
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

/// Whether a place has a string or an array.
#[inline(always)]
pub fn has_block_items(place_items: &[ItemValue]) -> bool {
    if place_items.len() >= FEWEST_WIDE_PLACES && has_fused_path() {
        // Safety: the processor has AVX2.
        return unsafe { has_blocks_widely(place_items) };
    }
    place_items.iter().any(ItemValue::is_block)
}

/// # Safety
/// The processor has AVX2.
#[target_feature(enable = "avx2")]
#[inline(never)]
unsafe fn has_blocks_widely(place_items: &[ItemValue]) -> bool {
    let (place_eights, last_places) = place_items.as_chunks::<8>();
    // Safety: each step reads places of the slice; only the bytes of the
    // types are looked at.
    unsafe {
        let mut most_marks = _mm256_setzero_si256();
        for place_eight in place_eights {
            let pair_start = place_eight.as_ptr().cast::<__m256i>();
            let load_pair = |pair_index: usize| _mm256_loadu_si256(pair_start.add(pair_index));
            let first_marks = _mm256_max_epu8(load_pair(0), load_pair(1));
            let last_marks = _mm256_max_epu8(load_pair(2), load_pair(3));
            most_marks = _mm256_max_epu8(most_marks, _mm256_max_epu8(first_marks, last_marks));
        }
        let mut mark_lanes = [0_u8; 32];
        _mm256_storeu_si256(mark_lanes.as_mut_ptr().cast(), most_marks);
        mark_lanes[MARK_OFFSET] >= FIRST_BLOCK_MARK
            || mark_lanes[MARK_OFFSET + ARRAY_ITEM_SIZE] >= FIRST_BLOCK_MARK
            || last_places.iter().any(ItemValue::is_block)
    }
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
    let mut place_index = 0;
    if place_count >= FEWEST_WIDE_PLACES && has_fused_path() {
        place_index = place_count / 4 * 4;
        // Safety: the processor has AVX2; the places are the caller's.
        unsafe { write_run_widely(place_start, place_index, first_number, number_step) };
    }
    while place_index < place_count {
        // Safety: as above.
        unsafe {
            place_start
                .add(place_index)
                .write(ItemValue::create_integer(
                    first_number.wrapping_add(number_step.wrapping_mul(place_index as i64)),
                ));
        }
        place_index += 1;
    }
}

/// # Safety
/// As [`write_number_run`]'s, with AVX2; `place_count` is a whole number of
/// times 4.
#[target_feature(enable = "avx2")]
#[inline(never)]
unsafe fn write_run_widely(
    place_start: *mut ItemValue,
    place_count: usize,
    first_number: i64,
    number_step: i64,
) {
    // Safety: the caller's promise.
    unsafe {
        let load_lanes = |lane_items: [i64; 4]| _mm256_loadu_si256(lane_items.as_ptr().cast());
        let integer_mark = i64::from(INTEGER_MARK);
        let create_pair = |pair_number: i64| {
            let [first_lane, second_lane, ..] = join_lanes(integer_mark, pair_number);
            let [.., third_lane, last_lane] =
                join_lanes(integer_mark, pair_number.wrapping_add(number_step));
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
        for place_count in 0..40 {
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
                mixed_items[other_place] = ItemValue::create_filled(3, |_| 3).expect("room");
                assert_eq!(find_number_stop(&mixed_items, 2), other_place);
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
