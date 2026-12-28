<?php
// Everything epic 18 has built, in 1,000,000 turns, which are 10,000 passes
// of a foreach over a list of 100 values: arrays made, read and changed by
// their keys, gone through, and made of variables by their names. Every
// value comes from rand(), so no turn can use what another worked out.
// Totals that must be the same are counted in two ways and printed in pairs.
const SIZE_LISTS = [[], [7], [7, 'eight' => 8]];
$literal_total = 0;
$literal_check = 0;
$label_items = [];
$label_total = 0;
$label_check = 0;
$list_total = 0;
$list_check = 0;
$group_total = 0;
$group_check = 0;
$key_total = 0;
$key_check = 0;
$text_total = 0;
$text_check = 0;
$size_total = 0;
$size_check = 0;
$copy_total = 0;
$copy_check = 0;
$kept_list = [1, 2, 3, 4, 5, 6, 7, 8];
$walk_total = 0;
$walk_check = 0;
$apart_total = 0;
$apart_check = 0;
$names_total = 0;
$names_check = 0;
$global_total = 0;
$global_check = 0;
$turn_count = 0;
$turn_index = 0;
for ($pass_index = 0; $pass_index < 10000; $pass_index++) {
    $turn_list = [];
    for ($item_index = 0; $item_index < 100; $item_index++) {
        $turn_list[] = rand(100, 999);
    }
    foreach ($turn_list as $turn_place => $turn_value) {
        $turn_count++;
        // Arrays written as [...] and array(...), with keys and without.
        $first_number = $turn_value;
        $second_number = rand(100, 999);
        $number_pair = [$first_number, $second_number];
        $number_map = ['first' => $first_number, 'second' => $second_number, 7 => 1,];
        $old_form = array($second_number, 'name' => 'n' . $first_number);
        $literal_total += $number_pair[0] + $number_map['second'] + $number_map[7] + $old_form[0];
        $literal_total += $old_form['name'] === 'n' . $first_number;
        $literal_check += $first_number + 2 * $second_number + 2;

        // A small array of labels, written and read by its key.
        $label_number = rand(100, 999);
        $label_key = 'k' . $label_number % 50;
        $label_items[$label_key] = 'label ' . $label_number;
        $label_total += $label_items[$label_key] === 'label ' . $label_number;
        $label_items['last'] = $label_number;
        $label_total += $label_items['last'];
        $label_check += $label_number + 1;

        // A list that grows, and is read by its places.
        $number_list = [];
        for ($item_index = 0; $item_index < 5; $item_index++) {
            $number_list[] = $first_number + $item_index;
        }
        for ($item_index = 0; $item_index < 5; $item_index++) {
            $list_total += $number_list[$item_index];
        }
        $list_check += 5 * $first_number + 10;

        // Arrays in arrays, made on the way to what is written.
        $group_number = rand(0, 9);
        $item_number = rand(0, 9);
        $group_items[$group_number]['total'] ??= 0;
        $group_items[$group_number]['total'] += $item_number;
        $group_items[$group_number]['last'][$item_number] = $turn_index;
        $group_total += $group_items[$group_number]['last'][$item_number] - $turn_index + $item_number;
        $new_group['a']['b'][] = $item_number;
        $group_total += $new_group['a']['b'][0];
        unset($new_group);
        $group_check += 2 * $item_number;

        // isset, empty, ?? and unset of a key.
        $check_number = rand(10, 99);
        $check_items[$check_number] = $check_number;
        $key_total += isset($check_items[$check_number]);
        $key_total += isset($check_items['none' . $check_number]) ? 1 : 0;
        $key_total += empty($check_items[$check_number]) ? 0 : 1;
        $key_total += $check_items['none'] ?? $check_number;
        unset($check_items[$check_number]);
        $key_total += isset($check_items[$check_number]) ? 1 : 0;
        $key_check += 1 + ($check_number > 0) + $check_number;

        // Elements inside a string.
        $text_items['name'] = 'n' . $label_number;
        $text_items[3] = $label_number;
        $label_text = "[$text_items[name]] {$text_items['name']}: $text_items[3]";
        $text_total += $label_text === '[n' . $label_number . '] n' . $label_number . ': ' . $label_number;
        $text_check++;

        // count, sizeof, an array as a condition, (array), and an array in a
        // constant.
        $size_number = rand(0, 2);
        $size_list = SIZE_LISTS[$size_number];
        $size_total += count($size_list) + sizeof(SIZE_LISTS);
        if ($size_list) { $size_total++; }
        $cast_list = (array) $size_number;
        $size_total += $cast_list[0] + count($cast_list);
        $size_check += 2 * $size_number + ($size_number > 0) + 4;

        // An array given to a function, which gives back a changed copy.
        $place_number = rand(0, 7);
        $changed_list = change_copy($kept_list, $place_number, $first_number);
        $copy_total += $changed_list[$place_number] + $kept_list[$place_number] + count($changed_list);
        $copy_total += $changed_list == $kept_list ? 1 : 0;
        $copy_check += $first_number + $place_number + 9 + ($first_number == $place_number + 1);

        // foreach over the keys and values of a small array, and the array's
        // own pointer.
        foreach ($number_map as $map_key => $map_value) {
            if ($map_key === 7) { break; }
            $walk_total += $map_value;
        }
        $walk_total += next($number_map) + end($number_list) + key($number_list);
        $walk_check += 2 * $first_number + 2 * $second_number + 8;

        // Two values a function returns, taken apart, swapped, and given on
        // from an array to a function that takes any number of them.
        [$low_number, $high_number] = order_pair($first_number, $second_number);
        [$low_number, $high_number] = [$high_number, $low_number];
        $apart_total += add_rest($low_number, ...[$high_number, 3]);
        $apart_check += $first_number + $second_number + 5;
        $turn_index = $pass_index * 100 + $turn_place + 1;
    }

    // Once a pass: variables put in an array by their names and taken out
    // of one again, and a total a function keeps in $GLOBALS.
    $pass_number = rand(100, 999);
    $packed_items = pack_values($pass_number, 'p' . $pass_number);
    $names_total += unpack_values($packed_items);
    $names_check += $pass_number + 3;
    $global_check += add_global($pass_number);
}

function pack_values($pass_number, $pass_label) {
    return compact('pass_number', 'pass_label');
}

function unpack_values($packed_items) {
    $taken_count = extract($packed_items);
    return $taken_count + $pass_number + ($pass_label === 'p' . $pass_number);
}

function add_global($added_number) {
    $GLOBALS['global_total'] += $added_number;
    return $added_number;
}

function change_copy($given_list, $place_number, $new_number) {
    $given_list[$place_number] = $new_number;
    return $given_list;
}

function order_pair($left_number, $right_number) {
    if ($left_number > $right_number) { return [$right_number, $left_number]; }
    return [$left_number, $right_number];
}

function add_rest($start_number, ...$rest_items) {
    return $start_number + $rest_items[0] + $rest_items[1] + count($rest_items);
}
echo "\ntotals\n";
echo $literal_total, ' ', $literal_check, "\n";
echo $label_total, ' ', $label_check, "\n";
echo count($label_items), " 51\n";
echo $list_total, ' ', $list_check, "\n";
echo $group_total, ' ', $group_check, "\n";
echo count($group_items), " 10\n";
echo $key_total, ' ', $key_check, "\n";
echo count($check_items), " 0\n";
echo $text_total, ' ', $text_check, "\n";
echo $size_total, ' ', $size_check, "\n";
echo $copy_total, ' ', $copy_check, "\n";
echo $walk_total, ' ', $walk_check, "\n";
echo $apart_total, ' ', $apart_check, "\n";
echo $names_total, ' ', $names_check, "\n";
echo $global_total, ' ', $global_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
