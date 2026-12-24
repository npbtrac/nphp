<?php
// The short ways interpreter mode has for the elements of an array in a
// loop that only counts: an element read right after it was written, a
// number added to an element `??=` found, and a key looked for in an
// array that can't have it. Each must give what PHP gives for every
// kind of value, key and array, and for the cases they leave alone.
function show_error($error_level, $error_text)
{
    echo "[", $error_level, " ", $error_text, "]\n";
    return true;
}
set_error_handler('show_error');

// Written, then read by the same key: a whole number, a string, an array,
// null, true and a float as the value.
$plain_items = [];
$number_total = 0;
$text_total = 0;
$set_total = 0;
for ($turn_index = 0; $turn_index < 60; $turn_index++) {
    $key_number = $turn_index % 7;
    $plain_items[$key_number] = $turn_index;
    $number_total += $plain_items[$key_number];
    $key_text = 'k' . $turn_index % 5;
    $label_text = 'v' . $turn_index;
    $plain_items[$key_text] = $label_text;
    $text_total += $plain_items[$key_text] === 'v' . $turn_index ? 1 : 0;
    $plain_items['last'] = $turn_index;
    $number_total += $plain_items['last'];
    $plain_items[$key_number] = $turn_index;
    $set_total += isset($plain_items[$key_number]) ? 1 : 0;
    $plain_items[$key_number] = $turn_index % 4;
    $set_total += empty($plain_items[$key_number]) ? 0 : 10;
    $plain_items[$key_number] = $turn_index;
    $number_total += $plain_items[$key_number] ?? 1000;
}
echo $number_total, ' ', $text_total, ' ', $set_total, ' ', count($plain_items), "\n";

$mixed_items = [];
$null_value = null;
$true_value = true;
$float_value = 1.5;
$empty_list = [];
$full_list = [4, 5];
$mixed_total = 0;
$other_total = 0;
for ($turn_index = 0; $turn_index < 30; $turn_index++) {
    $key_number = $turn_index % 4;
    $mixed_items[$key_number] = $null_value;
    $mixed_total += isset($mixed_items[$key_number]) ? 1 : 0;
    $mixed_items[$key_number] = $null_value;
    $mixed_total += $mixed_items[$key_number] ?? 100;
    $mixed_items[$key_number] = $true_value;
    $mixed_total += $mixed_items[$key_number] ? 3 : 0;
    $mixed_items[$key_number] = $empty_list;
    $mixed_total += isset($mixed_items[$key_number]) ? 5 : 0;
    $mixed_items[$key_number] = $empty_list;
    $mixed_total += empty($mixed_items[$key_number]) ? 7 : 0;
    $mixed_items[$key_number] = $full_list;
    $mixed_total += empty($mixed_items[$key_number]) ? 0 : 11;
    $mixed_items[$key_number] = $full_list;
    $read_list = $mixed_items[$key_number];
    $read_list[] = $turn_index;
    $other_total += count($read_list) + count($mixed_items[$key_number]) + count($full_list);
    $mixed_items[$key_number] = $float_value;
    $other_total += $mixed_items[$key_number] * 2;
}
echo $mixed_total, ' ', $other_total, ' ', count($full_list), ' ', count($mixed_items), "\n";

// A value made for the write, the array stored in itself, a key that
// changes between the two, another array and another key.
$made_items = [];
$other_items = [9 => 90, 'k1' => 91];
$made_total = 0;
$count_total = 0;
for ($turn_index = 0; $turn_index < 30; $turn_index++) {
    $key_number = $turn_index % 3;
    $made_items[$key_number] = 't' . $turn_index;
    $made_total += $made_items[$key_number] === 't' . $turn_index ? 1 : 0;
    $made_items[$key_number] = $turn_index + 1;
    $made_total += $made_items[$key_number];
    $made_items[5] = $made_items;
    $count_total += count($made_items[5]);
    $made_items[5] = 0;
    $made_items[$key_number] = $turn_index;
    $made_total += $other_items[9] + $made_items[$key_number + 1] ?? 0;
    $next_number = ($turn_index + 1) % 3;
    $made_items[$key_number] = $turn_index * 2;
    $made_total += $made_items[$next_number] ?? 500;
}
echo $made_total, ' ', $count_total, ' ', count($made_items), "\n";

// The same on a path of keys.
$group_items = [];
$path_total = 0;
$fresh_total = 0;
for ($turn_index = 0; $turn_index < 60; $turn_index++) {
    $group_key = $turn_index % 6;
    $item_key = $turn_index % 4;
    $group_items[$group_key]['last'][$item_key] = $turn_index;
    $path_total += $group_items[$group_key]['last'][$item_key] - $turn_index + 1;
    $group_items[$group_key]['name'] = 'g' . $group_key;
    $path_total += $group_items[$group_key]['name'] === 'g' . $group_key ? 2 : 0;
    $group_items[$group_key]['list'][] = $turn_index;
    $path_total += $group_items[$group_key]['list'][0];
    $fresh_items['a']['b'][] = $item_key;
    $fresh_total += $fresh_items['a']['b'][0] + count($fresh_items['a']['b']);
    unset($fresh_items);
}
echo $path_total, ' ', $fresh_total, ' ', count($group_items), "\n";

// `??=` then `+=` on one path: no element yet, a whole number, null, a
// float, a string of digits, the largest whole number, and an array
// something else uses too.
$sum_items = [];
$kept_copy = [];
$sum_check = 0;
for ($turn_index = 0; $turn_index < 60; $turn_index++) {
    $group_key = $turn_index % 5;
    $added_number = $turn_index % 9;
    $sum_items[$group_key]['total'] ??= 0;
    $sum_items[$group_key]['total'] += $added_number;
    $sum_items[$group_key]['count'] ??= 10;
    $sum_items[$group_key]['count'] += 1;
    $sum_check += $added_number + 1;
    if ($turn_index === 20) {
        $kept_copy = $sum_items;
    }
    if ($turn_index === 30) {
        $sum_items[1]['total'] = null;
        $sum_items[2]['total'] = 2.5;
        $sum_items[3]['total'] = '40';
        $sum_items[4]['total'] = PHP_INT_MAX;
    }
}
echo $sum_check, "\n";
for ($group_key = 0; $group_key < 5; $group_key++) {
    echo $group_key, ': ', $sum_items[$group_key]['total'], ' ', $sum_items[$group_key]['count'];
    echo ' | ', $kept_copy[$group_key]['total'], ' ', $kept_copy[$group_key]['count'], "\n";
}

// The number added is not a whole number, or is the element itself.
$float_items = [];
$float_step = 0.5;
$text_step = '3';
for ($turn_index = 0; $turn_index < 20; $turn_index++) {
    $group_key = $turn_index % 2;
    $float_items[$group_key]['f'] ??= 1;
    $float_items[$group_key]['f'] += $float_step;
    $float_items[$group_key]['t'] ??= 1;
    $float_items[$group_key]['t'] += $text_step;
    $float_items[$group_key]['s'] ??= 1;
    $float_items[$group_key]['s'] += $float_items[$group_key]['s'];
}
echo $float_items[0]['f'], ' ', $float_items[1]['t'], ' ', $float_items[1]['s'], "\n";

// Keys that an array of whole-number keys, a list or an empty array
// can't have, until it has one.
$number_items = [];
$list_items = [3, 4, 5];
$none_items = [];
$miss_total = 0;
$hit_total = 0;
for ($turn_index = 0; $turn_index < 60; $turn_index++) {
    $key_number = $turn_index % 10;
    $number_items[$key_number + 5] = $key_number;
    $miss_total += isset($number_items['none' . $key_number]) ? 1 : 0;
    $miss_total += $number_items['none'] ?? 2;
    $miss_total += isset($list_items['item' . $key_number]) ? 1 : 0;
    $miss_total += $list_items['name'] ?? 3;
    $miss_total += isset($none_items['none' . $key_number]) ? 1 : 0;
    $miss_total += isset($none_items[$key_number]) ? 1 : 0;
    $miss_total += empty($none_items[$key_number]) ? 5 : 0;
    $miss_total += $none_items[$key_number] ?? 7;
    // Keys that are whole numbers though they are joined.
    $hit_total += isset($number_items['' . ($key_number + 5)]) ? 1 : 0;
    $hit_total += isset($number_items[1 . $key_number]) ? 10 : 0;
    $hit_total += isset($number_items['-' . $key_number]) ? 100 : 0;
    if ($turn_index === 40) {
        $number_items['none3'] = 1000;
        $number_items['none'] = 2000;
        $number_items[-4] = 1;
        $list_items['name'] = 3000;
        $list_items['item7'] = 1;
    }
    unset($number_items[$key_number + 5]);
    $miss_total += isset($number_items[$key_number + 5]) ? 1 : 0;
}
echo $miss_total, ' ', $hit_total, ' ', count($number_items), ' ', count($list_items), "\n";

// What is not there read with its warning, and what is no array.
$warn_items = [];
$text_value = 'abcdef';
$warn_total = 0;
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $key_number = $turn_index + 1;
    $warn_total += $warn_items[$key_number] ?? 1;
    $warn_total += $warn_items[$key_number];
    $text_value[$key_number] = 'xyz';
    $warn_total += $text_value[$key_number] === 'x' ? 10 : 0;
    $warn_items['w' . $turn_index] = $turn_index;
    $warn_total += $warn_items['v' . $turn_index];
}
echo $warn_total, ' ', $text_value, ' ', count($warn_items), "\n";

// A string compared with one joined for the comparison alone: the same
// bytes or not, a longer string, the joined side on the left, a side
// that is no string, and parts that are no strings and no whole numbers.
$same_total = 0;
$other_total = 0;
$long_prefix = 'a label of many bytes ';
$half_value = 0.5;
$kept_text = '';
for ($turn_index = -5; $turn_index < 40; $turn_index++) {
    $label_text = 'label ' . $turn_index % 7;
    $same_total += $label_text === 'label ' . $turn_index % 7 ? 1 : 0;
    $same_total += $label_text === 'label ' . $turn_index ? 10 : 0;
    $same_total += $label_text !== 'label ' . $turn_index ? 100 : 0;
    $same_total += 'label ' . $turn_index % 7 === $label_text ? 1000 : 0;
    $long_text = $long_prefix . $turn_index;
    $other_total += $long_text === $long_prefix . $turn_index ? 1 : 0;
    $other_total += $long_text !== 'a label of many bytes ' . ($turn_index + 1) ? 10 : 0;
    $other_total += $turn_index === 'label ' . $turn_index ? 100 : 0;
    $other_total += $turn_index !== '' . $turn_index ? 1000 : 0;
    $other_total += $label_text === 'l' . $half_value ? 10000 : 0;
    $other_total += $label_text === 'lab' . 'el ' . $turn_index % 7 ? 100000 : 0;
    $number_text = '' . $turn_index;
    $other_total += $number_text === '' . $turn_index ? 1000000 : 0;
    $other_total += $number_text === $turn_index . '' ? 1000000 : 0;
    $kept_text = 'kept ' . $turn_index;
    $other_total += $kept_text === $label_text ? 1 : 0;
}
echo $same_total, ' ', $other_total, ' ', $kept_text, "\n";

// The same where the comparison is a value that is counted.
$same_total = 0;
$other_total = 0;
$null_value = null;
$list_value = ['label 1'];
for ($turn_index = -5; $turn_index < 40; $turn_index++) {
    $label_text = 'label ' . $turn_index % 7;
    $same_total += $label_text === 'label ' . $turn_index % 7;
    $same_total += 10 * ($label_text === 'label ' . $turn_index);
    $same_total += 100 * ($label_text !== 'label ' . $turn_index);
    $same_total += 1000 * ('label ' . $turn_index % 7 === $label_text);
    $long_text = $long_prefix . $turn_index;
    $other_total += $long_text === $long_prefix . $turn_index;
    $other_total += 10 * ($long_text !== 'a label of many bytes ' . ($turn_index + 1));
    $other_total += 100 * ($turn_index === 'label ' . $turn_index);
    $other_total += 1000 * ($turn_index !== '' . $turn_index);
    $other_total += 10000 * ($label_text === 'l' . $half_value);
    $other_total += 100000 * ($label_text === 'lab' . 'el ' . $turn_index % 7);
    $number_text = '' . $turn_index;
    $other_total += 1000000 * ($number_text === '' . $turn_index);
    $other_total += 1000000 * ($number_text === $turn_index . '');
    $other_total += $null_value === 'label ' . $turn_index;
    $other_total += $null_value !== 'label ' . $turn_index;
    $other_total += $list_value === 'label ' . $turn_index;
    $other_total += $list_value[0] === 'label ' . $turn_index;
}
echo $same_total, ' ', $other_total, "\n";
