<?php
// Rows, counts and looks for a key whose shapes and values change from one
// to the next.
function write_value($shown_value) {
    if ($shown_value === (array)$shown_value) {
        $shown_text = '[';
        foreach ($shown_value as $item_key => $item_value) {
            $shown_text .= ($item_key === (int)$item_key ? $item_key : "'$item_key'") . '=' . write_value($item_value) . ',';
        }
        return $shown_text . ']';
    }
    return $shown_value === (string)$shown_value ? "'$shown_value'" : ($shown_value === null ? 'null' : (string)$shown_value);
}
function show_value($shown_value) { echo write_value($shown_value), "\n"; }
function read_first($read_items, $most_count) {
    $first_items = [];
    foreach ($read_items as $item_key => $item_value) {
        $first_items[] = "$item_key=$item_value";
        if (count($first_items) >= $most_count) {
            break;
        }
    }
    return $first_items;
}

// Rows of other keys, other orders and other values.
$mixed_rows = [
    ['id' => 'a', 'n' => 1], ['id' => 'b', 'n' => 2], ['id' => 'a', 'n' => 3], [5 => 1],
    ['n' => 4, 'id' => 'c'], ['id' => 7, 'n' => 5], ['id' => 'a name that is not short', 'n' => 6],
    ['id' => 'z', 'n' => [1, 2]], ['id' => 'a', 'n' => 'text'],
];
show_value(array_column($mixed_rows, 'n'));
show_value(array_column($mixed_rows, 'n', 'id'));
show_value(array_column($mixed_rows, 'id', 'none'));
show_value(array_column($mixed_rows, null, 'id'));
show_value(array_column($mixed_rows, 5));
$many_rows = [];
$negative_rows = [];
for ($row_index = 0; $row_index < 300; $row_index++) {
    $many_rows[] = ['id' => $row_index % 2 ? 'k' . ($row_index % 90) : $row_index % 70 + 1, 'n' => $row_index, 't' => 'v' . $row_index];
    $negative_rows[] = ['id' => -$row_index - 5, 'n' => $row_index];
}
show_value(array_column($many_rows, 't', 'id'));
show_value(read_first(array_column($many_rows, 'n', 't'), 90));
$negative_items = array_column($negative_rows, 'n', 'id');
$negative_items[] = 'next';
show_value(array_key_last($negative_items));
show_value(array_column([], 'n', 'id'));
show_value(array_column([['x' => 1]], 'n', 'id'));

// Counts: numbers past a byte, strings of eight bytes, both kinds.
foreach ([
    [1, 2, 1, 300, 44, 300], [256, 0, 512, 256], [-1, 255, -1], [1, '1', 1], ['a', 'b', 'a', 'bb', '1', 'a'],
    ['a', 'abcdefg', 'abcdefgh', 'a'], ['b', 'a', 'b', 'c', 'b', 'a', 'd', 'e', 'f', 'b', 'g'],
    ['aa', 'ab', 'aa', '', 'ab', 'aa', 'ab', 'x', 'y'], [5, 5, 5, 5, 5, 5, 5, 5, 5, 5, 5, 5],
] as $counted_list) {
    $value_counts = array_count_values($counted_list);
    show_value($value_counts);
    $value_counts[] = 9;
    show_value(array_key_last($value_counts));
}
$number_list = [];
$name_list = [];
$same_list = [];
for ($item_index = 0; $item_index < 700; $item_index++) {
    $number_list[] = $item_index * 7 % 301;
    $name_list[] = 'w' . ($item_index * 7 % 201);
}
for ($item_index = 0; $item_index < 255; $item_index++) {
    $same_list[] = 'q';
}
show_value(read_first(array_count_values($number_list), 400));
show_value(read_first(array_count_values($name_list), 400));
show_value(array_count_values($same_list));
$same_list[] = 'q';
show_value(array_count_values($same_list));

// Short strings of each length, read several at once, with one other value
// at each place of the list.
$short_names = ['a', 'bc', 'def', 'ghij', 'klmno', 'pqrstu', 'vwxyzab', "\xc3\xa9", 'Z'];
$written_text = '';
foreach (['', '5', 'x5', '12345678', 'abcdefgh', 'a string that is not short', 7, 0, "\0b"] as $other_value) {
    for ($list_size = 7; $list_size < 22; $list_size += 3) {
        for ($other_place = 0; $other_place < $list_size; $other_place++) {
            $name_list = [];
            for ($item_index = 0; $item_index < $list_size; $item_index++) {
                $name_list[] = $short_names[($item_index * 5 + $list_size) % 9];
            }
            $name_list[$other_place] = $other_value;
            foreach (array_count_values($name_list) as $counted_value => $value_count) {
                $written_text .= $counted_value . $value_count;
            }
        }
    }
    echo sum_text($written_text), ' ';
}
echo "\n";
function sum_text($summed_text) {
    $text_sum = 7;
    for ($byte_index = 0; isset($summed_text[$byte_index]); $byte_index++) {
        $text_sum = ($text_sum * 31 + ($summed_text[$byte_index] <=> 'm') + 2 + ($summed_text[$byte_index] <=> '3')) % 1000003;
    }
    return $text_sum;
}

// Whether an array has a key: of each kind, in arrays of each form.
$named_items = ['a' => 1, 'n' => null, 5 => 2, 'a key that is not short' => 3, -3 => 0];
unset($named_items['a']);
$holed_list = [1, 2, 3];
unset($holed_list[1]);
$asked_keys = ['a', 'n', 5, '5', '05', -3, '-3', 'a key that is not short', 'another key that is not', '', 0, 1, 2, 3, -1, PHP_INT_MAX, '0', '1', 1.0, true];
foreach ([$named_items, [1, null, 3], [3 => 1, 1 => 2], [], $holed_list] as $asked_items) {
    foreach ($asked_keys as $asked_key) {
        echo write_value($asked_key), array_key_exists($asked_key, $asked_items) ? 'Y' : 'n', isset($asked_items[$asked_key]) ? 'S' : '-', ' ';
    }
    echo "\n";
}
$named_table = [];
$number_table = [];
$found_count = 0;
for ($item_index = 0; $item_index < 200; $item_index++) {
    $named_table['k' . $item_index] = null;
    $number_table[$item_index * 3 + 1] = $item_index;
}
for ($item_index = 0; $item_index < 700; $item_index++) {
    $found_count += array_key_exists('k' . $item_index, $named_table) ? 1 : 0;
    $found_count += array_key_exists($item_index, $number_table) ? 1000 : 0;
    $found_count += isset($named_table['k' . $item_index]) ? 1000000 : 0;
}
echo $found_count, "\n";

// An array that is written in the script.
function find_written($asked_key) {
    $written_items = ['a' => 1, 0 => 2, 'bc' => null, 7 => 3, 'k1' => 4, 'longer than seven' => 5];
    return (array_key_exists($asked_key, $written_items) ? 'Y' : 'n') . (isset($written_items[$asked_key]) ? 'S' : '-');
}
foreach (['a', 0, '0', 'bc', 7, 'k1', 'k2', 'longer than seven', 'longer than seve', 1, 8, 'z'] as $asked_key) {
    echo find_written($asked_key), ' ';
}
echo "\n";
