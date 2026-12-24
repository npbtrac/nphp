<?php
// An element written, then read at once by the same keys: compiled mode
// takes the element where the write left it, and must give what PHP
// gives for every kind of array, key and value, and for what is no array.
function show_error($error_level, $error_text)
{
    echo "[", $error_level, " ", $error_text, "]\n";
    return true;
}
set_error_handler('show_error');

$plain_items = [];
$sum_total = 0;
for ($turn_index = 0; $turn_index < 40; $turn_index++) {
    $key_number = $turn_index % 7;
    $key_text = 'k' . $turn_index % 5;
    // A whole number's key, a string's and one written here.
    $plain_items[$key_number] = $turn_index;
    $sum_total += $plain_items[$key_number];
    $plain_items[$key_text] = $turn_index * 2;
    $sum_total += $plain_items[$key_text] - 1;
    $plain_items['last'] = $turn_index + 3;
    $sum_total += $plain_items['last'];
    // Strings and arrays: the element and the value read are two uses.
    $plain_items[$key_text] = 'text ' . $turn_index;
    $read_text = $plain_items[$key_text];
    $plain_items[$key_text] = [$turn_index, 'in'];
    $read_list = $plain_items[$key_text];
    $read_list[] = 'more';
    echo $read_text, ' ', count($read_list), ' ', count($plain_items[$key_text]), "\n";
    // Looked at without a warning.
    $plain_items[$key_number] = $turn_index % 3 ? $turn_index % 2 : null;
    echo isset($plain_items[$key_number]) ? 'set' : 'none';
    $plain_items[$key_number] = $turn_index % 3 ? $turn_index % 2 : null;
    echo empty($plain_items[$key_number]) ? ' empty' : ' full';
    $plain_items[$key_number] = $turn_index % 3 ? $turn_index % 2 : null;
    echo ' ', $plain_items[$key_number] ?? 'other', "\n";
}
echo $sum_total, ' ', count($plain_items), "\n";

// An array two variables hold: the write makes the variable's own first.
$first_map = ['a' => 1, 'b' => 2];
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    $second_map = $first_map;
    $second_map['a'] = $turn_index + 10;
    echo $second_map['a'], ' ', $first_map['a'], ' ';
    $first_map['c'] = $turn_index;
    echo $first_map['c'], ' ', count($second_map), ' ', count($first_map), "\n";
}

// Keys that are another key once they are an array's: the same element.
$mixed_items = [];
$mixed_items['8'] = 'eight';
echo $mixed_items['8'], ' ';
$mixed_items[8] = 'eight again';
echo $mixed_items[8], ' ', count($mixed_items), "\n";
$mixed_items[true] = 'one';
echo $mixed_items[true], ' ';
$mixed_items[null] = 'empty';
echo $mixed_items[null], ' ';
$mixed_items[2.7] = 'two';
echo $mixed_items[2.7], ' ', count($mixed_items), "\n";
$mixed_items['08'] = 'text key';
echo $mixed_items['08'], ' ', count($mixed_items), "\n";

// Paths of keys, made as they are written.
$tree_items = [];
$path_total = 0;
for ($turn_index = 0; $turn_index < 30; $turn_index++) {
    $group_number = $turn_index % 4;
    $item_number = $turn_index % 3;
    $tree_items[$group_number]['last'][$item_number] = $turn_index;
    $path_total += $tree_items[$group_number]['last'][$item_number] - $item_number;
    $tree_items['all'][$group_number] = 'g' . $turn_index;
    echo $tree_items['all'][$group_number], ' ';
    $tree_items[$group_number]['name'] = [$turn_index];
    echo count($tree_items[$group_number]['name']), isset($tree_items[$group_number]['name']) ? '+' : '-';
}
echo "\n", $path_total, ' ', count($tree_items), ' ', count($tree_items[1]['last']), "\n";

// What is no array: a string's character, and a variable with no value.
$text_value = 'abcdef';
$text_value[2] = 'X';
echo $text_value[2], ' ', $text_value, "\n";
$new_items[3] = 'made';
echo $new_items[3], ' ', count($new_items), "\n";
$null_value = null;
$null_value['key'] = 'opened';
echo $null_value['key'], "\n";
$kept_items = ['x' => 1];
$kept_items['x'] = $missing_value;
echo isset($kept_items['x']) ? 'set' : 'none', ' ', count($kept_items), "\n";
$kept_items[$missing_key] = 4;
echo $kept_items[$missing_key], ' ', count($kept_items), "\n";

// Taken out, then written again: a key that was looked up before.
$label_items = ['name' => 'first', 'size' => 1];
for ($turn_index = 0; $turn_index < 8; $turn_index++) {
    $label_key = $turn_index % 2 ? 'name' : 'size';
    $label_items[$label_key] = 'again ' . $turn_index;
    echo $label_items[$label_key], ' ';
    unset($label_items[$label_key]);
    echo isset($label_items[$label_key]) ? 'still' : 'gone', ' ';
    $label_items[$label_key] = $turn_index;
    echo $label_items[$label_key], ' ', count($label_items), "\n";
}

// In a function: its own variables, and one it was given.
function write_and_read($given_items, $given_key)
{
    $given_items[$given_key] = 'in ' . $given_key;
    $read_value = $given_items[$given_key];
    $given_items['n'][$given_key] = $given_key;
    return $read_value . ' ' . $given_items['n'][$given_key] . ' ' . count($given_items);
}
$outer_items = ['a' => 1];
for ($turn_index = 0; $turn_index < 5; $turn_index++) {
    echo write_and_read($outer_items, 'k' . $turn_index), ' ', write_and_read($outer_items, $turn_index), ' ', count($outer_items), "\n";
}
