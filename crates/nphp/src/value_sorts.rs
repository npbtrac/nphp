//! PHP's own way to sort, and the orders its functions on arrays sort by
//! (`SORT_NUMERIC` and the others): epic 21. Which values are compared,
//! and in what order, is PHP's too: with values that have no order among
//! them (`'10'`, `'9a'` and `9`), what comes out depends on it, and so
//! does how often PHP warns.

use crate::php_messages::NoticeList;
use crate::value_rules::*;

pub const NUMERIC_SORT: i64 = 1;
pub const TEXT_SORT: i64 = 2;
pub const LOCALE_SORT: i64 = 5;
pub const NATURAL_SORT: i64 = 6;
/// `SORT_FLAG_CASE`, beside [`TEXT_SORT`] or [`NATURAL_SORT`].
pub const FOLDED_SORT_FLAG: i64 = 8;

/// Up to how many values are sorted by [`insert_values`].
const MOST_INSERTED: usize = 16;

/// PHP's `zend_sort` (`Zend/zend_sort.c`, after libc++'s `std::sort`).
/// `is_after` says whether the first of two is greater than the second.
pub fn sort_values(sorted_values: &mut [u32], is_after: &mut dyn FnMut(u32, u32) -> bool) {
    let mut sorted_values = sorted_values;
    while sorted_values.len() > MOST_INSERTED {
        let value_count = sorted_values.len();
        let middle_index = value_count / 2;
        if value_count >> 10 != 0 {
            let quarter_count = middle_index / 2;
            sort_few(
                sorted_values,
                &[
                    0,
                    quarter_count,
                    middle_index,
                    middle_index + quarter_count,
                    value_count - 1,
                ],
                is_after,
            );
        } else {
            sort_few(sorted_values, &[0, middle_index, value_count - 1], is_after);
        }
        sorted_values.swap(1, middle_index);
        let pivot_value = sorted_values[1];
        let (mut low_index, mut high_index) = (2, value_count - 1);
        'split: loop {
            while is_after(pivot_value, sorted_values[low_index]) {
                low_index += 1;
                if low_index == high_index {
                    break 'split;
                }
            }
            high_index -= 1;
            if high_index == low_index {
                break;
            }
            while is_after(sorted_values[high_index], pivot_value) {
                high_index -= 1;
                if high_index == low_index {
                    break 'split;
                }
            }
            sorted_values.swap(low_index, high_index);
            low_index += 1;
            if low_index == high_index {
                break;
            }
        }
        sorted_values.swap(1, low_index - 1);
        let (low_values, high_values) = sorted_values.split_at_mut(low_index);
        let low_values = &mut low_values[..low_index - 1];
        // The shorter part is sorted first, as PHP does.
        if low_index - 1 < value_count - low_index {
            sort_values(low_values, is_after);
            sorted_values = high_values;
        } else {
            sort_values(high_values, is_after);
            sorted_values = low_values;
        }
    }
    insert_values(sorted_values, is_after);
}

/// Sorts the values at three places, or at four or five, each after the
/// first three moved down to where it belongs.
fn sort_few(
    sorted_values: &mut [u32],
    value_places: &[usize],
    is_after: &mut dyn FnMut(u32, u32) -> bool,
) {
    let mut check_pair = |sorted_values: &mut [u32], first_index: usize, second_index: usize| {
        is_after(
            sorted_values[value_places[first_index]],
            sorted_values[value_places[second_index]],
        )
    };
    let swap_pair = |sorted_values: &mut [u32], first_index: usize, second_index: usize| {
        sorted_values.swap(value_places[first_index], value_places[second_index]);
    };
    if !check_pair(sorted_values, 0, 1) {
        if check_pair(sorted_values, 1, 2) {
            swap_pair(sorted_values, 1, 2);
            if check_pair(sorted_values, 0, 1) {
                swap_pair(sorted_values, 0, 1);
            }
        }
    } else if !check_pair(sorted_values, 2, 1) {
        swap_pair(sorted_values, 0, 2);
    } else {
        swap_pair(sorted_values, 0, 1);
        if check_pair(sorted_values, 1, 2) {
            swap_pair(sorted_values, 1, 2);
        }
    }
    for last_index in 3..value_places.len() {
        let mut value_index = last_index;
        while value_index > 0 && check_pair(sorted_values, value_index - 1, value_index) {
            swap_pair(sorted_values, value_index - 1, value_index);
            value_index -= 1;
        }
    }
}

/// PHP's `zend_insert_sort`.
fn insert_values(sorted_values: &mut [u32], is_after: &mut dyn FnMut(u32, u32) -> bool) {
    match sorted_values.len() {
        0 | 1 => {}
        2 => {
            if is_after(sorted_values[0], sorted_values[1]) {
                sorted_values.swap(0, 1);
            }
        }
        value_count @ 3..=5 => {
            sort_few(sorted_values, &[0, 1, 2, 3, 4][..value_count], is_after);
        }
        value_count => {
            for value_index in 1..value_count {
                let moved_value = sorted_values[value_index];
                let mut new_index = value_index - 1;
                if !is_after(sorted_values[new_index], moved_value) {
                    continue;
                }
                if value_index < 6 {
                    while new_index != 0 {
                        new_index -= 1;
                        if !is_after(sorted_values[new_index], moved_value) {
                            new_index += 1;
                            break;
                        }
                    }
                } else {
                    // By two at a time.
                    loop {
                        new_index -= 2;
                        if !is_after(sorted_values[new_index], moved_value) {
                            new_index += 1;
                            if !is_after(sorted_values[new_index], moved_value) {
                                new_index += 1;
                            }
                            break;
                        }
                        if new_index == 0 {
                            break;
                        }
                        if new_index == 1 {
                            new_index = 0;
                            if is_after(moved_value, sorted_values[0]) {
                                new_index = 1;
                            }
                            break;
                        }
                    }
                }
                sorted_values[new_index..=value_index].rotate_right(1);
            }
        }
    }
}

/// How two values are ordered under a sort's flags: below 0, 0 or above.
pub fn compare_sorted(
    sort_flags: i64,
    left_view: ValueView<'_>,
    right_view: ValueView<'_>,
    notice_list: &NoticeList,
) -> i8 {
    let is_folded = sort_flags & FOLDED_SORT_FLAG != 0;
    let sort_kind = sort_flags & !FOLDED_SORT_FLAG;
    if sort_kind == NUMERIC_SORT {
        let find_float =
            |value_view| match cast_value(CastKind::FloatNumber, value_view, notice_list) {
                Some(ValueView::FloatNumber(float_value)) => float_value,
                _ => 0.0,
            };
        let (left_float, right_float) = (find_float(left_view), find_float(right_view));
        return if left_float == right_float {
            0
        } else if left_float < right_float {
            -1
        } else {
            1
        };
    }
    if !matches!(sort_kind, TEXT_SORT | LOCALE_SORT | NATURAL_SORT) {
        return compare_loosely(left_view, right_view);
    }
    let (mut left_buffer, mut right_buffer) = (ValueBuffer::default(), ValueBuffer::default());
    let left_bytes = format_value(left_view, &mut left_buffer, notice_list);
    let right_bytes = format_value(right_view, &mut right_buffer, notice_list);
    match sort_kind {
        NATURAL_SORT => compare_naturally(left_bytes, right_bytes, is_folded),
        TEXT_SORT if is_folded => left_bytes
            .iter()
            .map(u8::to_ascii_lowercase)
            .cmp(right_bytes.iter().map(u8::to_ascii_lowercase))
            as i8,
        _ => order_bytes(left_bytes, right_bytes) as i8,
    }
}

/// PHP's `strnatcmp` and, when `is_folded`, `strnatcasecmp`
/// (`ext/standard/strnatcmp.c`, by Martin Pool).
pub fn compare_naturally(left_bytes: &[u8], right_bytes: &[u8], is_folded: bool) -> i8 {
    if left_bytes.is_empty() || right_bytes.is_empty() {
        return left_bytes.len().cmp(&right_bytes.len()) as i8;
    }
    // Past its end, a string has the 0 that PHP's strings end with.
    let read_byte =
        |text_bytes: &[u8], byte_index: usize| text_bytes.get(byte_index).copied().unwrap_or(0);
    let is_space = |text_byte: u8| matches!(text_byte, b' ' | 9..=13);
    let skip_zeros = |text_bytes: &[u8]| {
        text_bytes
            .windows(2)
            .take_while(|byte_pair| byte_pair[0] == b'0' && byte_pair[1].is_ascii_digit())
            .count()
    };
    let (mut left_index, mut right_index) = (skip_zeros(left_bytes), skip_zeros(right_bytes));
    loop {
        while is_space(read_byte(left_bytes, left_index)) {
            left_index += 1;
        }
        while is_space(read_byte(right_bytes, right_index)) {
            right_index += 1;
        }
        let mut left_byte = read_byte(left_bytes, left_index);
        let mut right_byte = read_byte(right_bytes, right_index);
        if left_byte.is_ascii_digit() && right_byte.is_ascii_digit() {
            // After a 0 the first other digit tells, as in a fraction; else
            // the longer number is the greater one.
            let is_fraction = left_byte == b'0' || right_byte == b'0';
            let mut digit_order = 0;
            loop {
                let left_digit = read_byte(left_bytes, left_index);
                let right_digit = read_byte(right_bytes, right_index);
                match (left_digit.is_ascii_digit(), right_digit.is_ascii_digit()) {
                    (false, false) => break,
                    (false, true) => return -1,
                    (true, false) => return 1,
                    (true, true) => {}
                }
                if digit_order == 0 {
                    digit_order = left_digit.cmp(&right_digit) as i8;
                    if digit_order != 0 && is_fraction {
                        return digit_order;
                    }
                }
                left_index += 1;
                right_index += 1;
            }
            if digit_order != 0 {
                return digit_order;
            }
            match (
                left_index == left_bytes.len(),
                right_index == right_bytes.len(),
            ) {
                (true, true) => return 0,
                (true, false) => return -1,
                (false, true) => return 1,
                (false, false) => {}
            }
            left_byte = left_bytes[left_index];
            right_byte = right_bytes[right_index];
        }
        if is_folded {
            left_byte = left_byte.to_ascii_uppercase();
            right_byte = right_byte.to_ascii_uppercase();
        }
        if left_byte != right_byte {
            return left_byte.cmp(&right_byte) as i8;
        }
        left_index += 1;
        right_index += 1;
        match (
            left_index >= left_bytes.len(),
            right_index >= right_bytes.len(),
        ) {
            (true, true) => return 0,
            (true, false) => return -1,
            (false, true) => return 1,
            (false, false) => {}
        }
    }
}
