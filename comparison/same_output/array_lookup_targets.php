<?php
// What a function on arrays gives, put where another array was: the new
// one may take its block, and nothing that reads the old one may see it.
function show_items($shown_name, $shown_items) {
    echo $shown_name, ':';
    foreach ($shown_items as $item_key => $item_value) {
        echo ' ', $item_key, '=', $item_value;
    }
    echo ' next ';
    $shown_items[] = 0;
    echo array_key_last($shown_items), "\n";
}
$seen_lists = [];
for ($turn_index = 1; $turn_index <= 6; ++$turn_index) {
    $named_items = [
        'x' . $turn_index => 'v' . $turn_index, 'y' => $turn_index, 'z' => $turn_index * 2,
        'n' . ($turn_index % 2) => 'a string that is not short ' . $turn_index,
    ];
    $key_list = array_keys($named_items);
    $kept_list = $key_list;
    $key_list[] = 'more';
    $key_list = array_keys($named_items);
    show_items('kept', $kept_list);
    show_items('keys', $key_list);

    // One that something else holds stays as it is.
    $value_list = array_values($named_items);
    $seen_lists[] = $value_list;
    $value_list = array_values($named_items);
    $value_list = array_values($value_list);
    show_items('values', $value_list);

    // Tables: of other sizes, and with keys that are strings of their own.
    $value_counts = array_count_values([$turn_index, $turn_index, 'a', 'b' . $turn_index, 'a']);
    show_items('counts', $value_counts);
    $value_counts = array_count_values(['a key that is not short ' . $turn_index, 'a', 5, 5]);
    show_items('counts', $value_counts);
    $value_counts = array_count_values([7, 8, 7, $turn_index + 20]);
    show_items('counts', $value_counts);
    $value_counts = array_count_values(['p', 'q', 'p', 'r' . $turn_index]);
    show_items('counts', $value_counts);

    $row_items = [['id' => $turn_index, 'n' => 'one' . $turn_index], ['id' => 2 + $turn_index, 'n' => 'two'], ['id' => 'k', 'n' => 'three']];
    $column_items = array_column($row_items, 'n', 'id');
    show_items('column', $column_items);
    $column_items = array_column($row_items, 'id', 'n');
    show_items('column', $column_items);
    $column_items = array_column($row_items, 'id');
    show_items('column', $column_items);

    $number_range = range(1, 4);
    $number_range = range(4, 1);
    $number_range = range('a', 'd');
    show_items('range', $number_range);
    $number_range = range(0.5, 3.5);
    show_items('range', $number_range);

    // The array the function reads is the target's own.
    $column_items = array_column($column_items, 'id');
    show_items('own', $column_items);
    $row_items = array_column($row_items, 'id');
    show_items('own', $row_items);
    $named_items = array_keys($named_items);
    show_items('own', $named_items);

    // The old one holds arrays.
    $nested_items = [[1], [2]];
    $nested_items = range(1, 2);
    show_items('nested', $nested_items);
    $nested_items = [[1], [2]];
    $nested_items = array_values(['a' => 'p', 'b' => 'q']);
    show_items('nested', $nested_items);

    // The call warns, so it is done the ordinary way.
    $value_counts = array_count_values([1, 2, 3, 1.5, null, 'x']);
    show_items('warned', $value_counts);
}
foreach ($seen_lists as $value_list) {
    show_items('seen', $value_list);
}

// A value past the first ones that is counted, or a key, the ordinary way.
$long_list = [];
$long_rows = [];
for ($item_index = 1; $item_index <= 700; ++$item_index) {
    $long_list[] = $item_index % 9 + 1;
    $long_rows[] = ['id' => $item_index % 40 + 1, 'v' => 'v' . $item_index % 7];
}
$long_list[] = 'an ordinary string at last';
$long_rows[] = ['id' => 'an ordinary string at last', 'v' => 1];
$long_counts = [1 => 'a', 2 => 'b'];
$long_column = ['a' => 'a', 'b' => 'b'];
for ($turn_index = 0; $turn_index < 3; ++$turn_index) {
    $long_counts = array_count_values($long_list);
    show_items('long counts', $long_counts);
    $long_column = array_column($long_rows, 'v', 'id');
    show_items('long column', $long_column);
    $long_column = array_column($long_rows, 'id', 'v');
    show_items('long column', $long_column);
}

// An array a loop walks, and one another variable holds.
$walked_items = [1, 2, 3];
foreach ($walked_items as $item_key => $item_value) {
    $walked_items = array_values(['a' => $item_value, 'b' => 9, 'c' => 9]);
    echo $item_key, $item_value, ' ';
}
show_items('walked', $walked_items);

// The least and the greatest of a list that changes each turn, which the
// call must hold no longer than it runs.
$number_list = [];
for ($item_index = 0; $item_index < 40; ++$item_index) {
    $number_list[] = $item_index * 7 % 40;
}
for ($turn_index = 0; $turn_index < 45; ++$turn_index) {
    $least_number = min($number_list);
    $copied_list = $number_list;
    $number_list[$turn_index % 40] = $turn_index * 3;
    $greatest_number = max($number_list);
    $number_list[$turn_index * 3 % 40] = -$turn_index;
    echo $least_number, ' ', $greatest_number, ' ', array_sum($copied_list), ' ';
}
echo array_sum($number_list), "\n";
