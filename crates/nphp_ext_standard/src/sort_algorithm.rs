//! PHP's sorting algorithm (php-src's `zend_sort()`): a hybrid insertion
//! sort for up to 16 elements and a quicksort with median-of-3 (or 5)
//! pivots above that. php-src derives it from LLVM libc++'s `std::sort`
//! (MIT / University of Illinois licence).
//!
//! The order of comparisons matters in PHP: a comparison callback that
//! prints, or that isn't consistent, gives PHP's exact output only when
//! the same pairs are compared in the same order. PHP's array sorts are
//! stable: equal elements keep their order, which the callers ensure by
//! breaking ties with the original position (see [`SortEntry`]).

use nphp_ext_api::NativeError;

/// One element being sorted, with its position before the sort (for
/// stability).
pub struct SortEntry<ItemType> {
    pub sort_item: ItemType,
    pub original_position: usize,
}

/// Compares two entries: greater than zero when the first goes after the
/// second. An error stops the sort.
pub type EntryComparator<'compare, ItemType> =
    dyn FnMut(&SortEntry<ItemType>, &SortEntry<ItemType>) -> Result<i32, NativeError> + 'compare;

/// Sorts `entry_items` with `compare_entry` as `zend_sort()` does.
pub fn sort_entry_items<ItemType>(
    entry_items: &mut [SortEntry<ItemType>],
    compare_entry: &mut EntryComparator<'_, ItemType>,
) -> Result<(), NativeError> {
    sort_range(entry_items, 0, entry_items.len(), compare_entry)
}

fn check_greater<ItemType>(
    entry_items: &[SortEntry<ItemType>],
    left_index: usize,
    right_index: usize,
    compare_entry: &mut EntryComparator<'_, ItemType>,
) -> Result<bool, NativeError> {
    Ok(compare_entry(&entry_items[left_index], &entry_items[right_index])? > 0)
}

fn sort_two<ItemType>(
    entry_items: &mut [SortEntry<ItemType>],
    first_index: usize,
    second_index: usize,
    compare_entry: &mut EntryComparator<'_, ItemType>,
) -> Result<(), NativeError> {
    if check_greater(entry_items, first_index, second_index, compare_entry)? {
        entry_items.swap(first_index, second_index);
    }
    Ok(())
}

fn sort_three<ItemType>(
    entry_items: &mut [SortEntry<ItemType>],
    first_index: usize,
    second_index: usize,
    third_index: usize,
    compare_entry: &mut EntryComparator<'_, ItemType>,
) -> Result<(), NativeError> {
    if !check_greater(entry_items, first_index, second_index, compare_entry)? {
        if !check_greater(entry_items, second_index, third_index, compare_entry)? {
            return Ok(());
        }
        entry_items.swap(second_index, third_index);
        if check_greater(entry_items, first_index, second_index, compare_entry)? {
            entry_items.swap(first_index, second_index);
        }
        return Ok(());
    }
    if !check_greater(entry_items, third_index, second_index, compare_entry)? {
        entry_items.swap(first_index, third_index);
        return Ok(());
    }
    entry_items.swap(first_index, second_index);
    if check_greater(entry_items, second_index, third_index, compare_entry)? {
        entry_items.swap(second_index, third_index);
    }
    Ok(())
}

fn sort_four<ItemType>(
    entry_items: &mut [SortEntry<ItemType>],
    index_items: [usize; 4],
    compare_entry: &mut EntryComparator<'_, ItemType>,
) -> Result<(), NativeError> {
    let [first_index, second_index, third_index, fourth_index] = index_items;
    sort_three(
        entry_items,
        first_index,
        second_index,
        third_index,
        compare_entry,
    )?;
    if check_greater(entry_items, third_index, fourth_index, compare_entry)? {
        entry_items.swap(third_index, fourth_index);
        if check_greater(entry_items, second_index, third_index, compare_entry)? {
            entry_items.swap(second_index, third_index);
            if check_greater(entry_items, first_index, second_index, compare_entry)? {
                entry_items.swap(first_index, second_index);
            }
        }
    }
    Ok(())
}

fn sort_five<ItemType>(
    entry_items: &mut [SortEntry<ItemType>],
    index_items: [usize; 5],
    compare_entry: &mut EntryComparator<'_, ItemType>,
) -> Result<(), NativeError> {
    let [
        first_index,
        second_index,
        third_index,
        fourth_index,
        fifth_index,
    ] = index_items;
    sort_four(
        entry_items,
        [first_index, second_index, third_index, fourth_index],
        compare_entry,
    )?;
    if check_greater(entry_items, fourth_index, fifth_index, compare_entry)? {
        entry_items.swap(fourth_index, fifth_index);
        if check_greater(entry_items, third_index, fourth_index, compare_entry)? {
            entry_items.swap(third_index, fourth_index);
            if check_greater(entry_items, second_index, third_index, compare_entry)? {
                entry_items.swap(second_index, third_index);
                if check_greater(entry_items, first_index, second_index, compare_entry)? {
                    entry_items.swap(first_index, second_index);
                }
            }
        }
    }
    Ok(())
}

/// `zend_insert_sort()` on `entry_items[range_start..range_start + entry_count]`.
fn insert_sort<ItemType>(
    entry_items: &mut [SortEntry<ItemType>],
    range_start: usize,
    entry_count: usize,
    compare_entry: &mut EntryComparator<'_, ItemType>,
) -> Result<(), NativeError> {
    let base_index = range_start;
    match entry_count {
        0 | 1 => Ok(()),
        2 => sort_two(entry_items, base_index, base_index + 1, compare_entry),
        3 => sort_three(
            entry_items,
            base_index,
            base_index + 1,
            base_index + 2,
            compare_entry,
        ),
        4 => sort_four(
            entry_items,
            [base_index, base_index + 1, base_index + 2, base_index + 3],
            compare_entry,
        ),
        5 => sort_five(
            entry_items,
            [
                base_index,
                base_index + 1,
                base_index + 2,
                base_index + 3,
                base_index + 4,
            ],
            compare_entry,
        ),
        _ => {
            let end_index = base_index + entry_count;
            let sentry_index = base_index + 6;
            // The first six: a plain insertion.
            for current_index in base_index + 1..sentry_index {
                let mut target_index = current_index - 1;
                if !check_greater(entry_items, target_index, current_index, compare_entry)? {
                    continue;
                }
                while target_index != base_index {
                    target_index -= 1;
                    if !check_greater(entry_items, target_index, current_index, compare_entry)? {
                        target_index += 1;
                        break;
                    }
                }
                entry_items[target_index..=current_index].rotate_right(1);
            }
            // The rest: the insertion point is searched two steps at a time.
            for current_index in sentry_index..end_index {
                let mut target_index = current_index - 1;
                if !check_greater(entry_items, target_index, current_index, compare_entry)? {
                    continue;
                }
                loop {
                    target_index -= 2;
                    if !check_greater(entry_items, target_index, current_index, compare_entry)? {
                        target_index += 1;
                        if !check_greater(entry_items, target_index, current_index, compare_entry)?
                        {
                            target_index += 1;
                        }
                        break;
                    }
                    if target_index == base_index {
                        break;
                    }
                    if target_index == base_index + 1 {
                        target_index -= 1;
                        if check_greater(entry_items, current_index, target_index, compare_entry)? {
                            target_index += 1;
                        }
                        break;
                    }
                }
                entry_items[target_index..=current_index].rotate_right(1);
            }
            Ok(())
        }
    }
}

/// `zend_sort()` on `entry_items[range_start..range_start + entry_count]`.
fn sort_range<ItemType>(
    entry_items: &mut [SortEntry<ItemType>],
    mut range_start: usize,
    mut entry_count: usize,
    compare_entry: &mut EntryComparator<'_, ItemType>,
) -> Result<(), NativeError> {
    loop {
        if entry_count <= 16 {
            return insert_sort(entry_items, range_start, entry_count, compare_entry);
        }
        let start_index = range_start;
        let end_index = range_start + entry_count;
        let half_offset = entry_count >> 1;
        let pivot_source = start_index + half_offset;
        if entry_count >> 10 != 0 {
            let quarter_offset = half_offset >> 1;
            sort_five(
                entry_items,
                [
                    start_index,
                    start_index + quarter_offset,
                    pivot_source,
                    pivot_source + quarter_offset,
                    end_index - 1,
                ],
                compare_entry,
            )?;
        } else {
            sort_three(
                entry_items,
                start_index,
                pivot_source,
                end_index - 1,
                compare_entry,
            )?;
        }
        entry_items.swap(start_index + 1, pivot_source);
        let pivot_index = start_index + 1;
        let mut left_index = pivot_index + 1;
        let mut right_index = end_index - 1;
        'partition: loop {
            while check_greater(entry_items, pivot_index, left_index, compare_entry)? {
                left_index += 1;
                if left_index == right_index {
                    break 'partition;
                }
            }
            right_index -= 1;
            if right_index == left_index {
                break 'partition;
            }
            while check_greater(entry_items, right_index, pivot_index, compare_entry)? {
                right_index -= 1;
                if right_index == left_index {
                    break 'partition;
                }
            }
            entry_items.swap(left_index, right_index);
            left_index += 1;
            if left_index == right_index {
                break 'partition;
            }
        }
        entry_items.swap(pivot_index, left_index - 1);
        // Recurse on the smaller part, loop on the larger one.
        if (left_index - 1) - start_index < end_index - left_index {
            sort_range(
                entry_items,
                start_index,
                left_index - start_index - 1,
                compare_entry,
            )?;
            range_start = left_index;
            entry_count = end_index - left_index;
        } else {
            sort_range(
                entry_items,
                left_index,
                end_index - left_index,
                compare_entry,
            )?;
            entry_count = left_index - start_index - 1;
        }
    }
}
