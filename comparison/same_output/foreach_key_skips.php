<?php
// A foreach that looks at its key first and adds up its values, in a loop
// that runs it again and again: what it does for that key is a `continue`,
// a `break`, a statement of its own or both, for a key that is a string or
// a number, at the start, in the middle, at the end or nowhere.
$value_tables = [
    ['name' => 1, 'size' => 2, 7 => 8],
    [5, 'name' => 3, 1 => 2, 'size' => 4, 7 => 8],
    [5, 6, 7],
    [2 => 5, 'other' => 6, 'name' => 9],
    ['name' => 'text', 1 => 2, 3 => 4],
    [1 => 2, 'name' => 2.5, 3 => 0.5],
    [],
];
foreach ($value_tables as $table_index => $value_table) {
    $skip_total = 0;
    $break_total = 0;
    $else_total = 0;
    $own_total = 0;
    $number_total = 0;
    $last_total = 0;
    for ($turn_index = 0; $turn_index < 5; $turn_index++) {
        foreach ($value_table as $item_key => $item_value) {
            if ($item_key === 'name') { continue; }
            $skip_total += $item_value;
        }
        echo $item_key ?? 'none', ' ', $item_value ?? 'none', "\n";
        foreach ($value_table as $item_key => $item_value) {
            if ($item_key === 'name') { break; }
            $break_total += $item_value;
        }
        foreach ($value_table as $item_key => $item_value) {
            if ($item_key === 'name') { $else_total += 100; } else { $else_total += $item_value; }
        }
        foreach ($value_table as $item_key => $item_value) {
            if ($item_key === 'name') { $own_total += 1000; continue; }
            $own_total += $item_value;
        }
        foreach ($value_table as $item_key => $item_value) {
            if ($item_key === 1) { continue; }
            if ($item_value === 'text') { continue; }
            $number_total += $item_value;
        }
        foreach ($value_table as $item_key => $item_value) {
            if ($item_key === 'name') { $last_total += 10; break; }
            $last_total += $item_value;
        }
    }
    echo $table_index, ': ', $skip_total, ' ', $break_total, ' ', $else_total, ' ', $own_total, ' ', $number_total, ' ', $last_total, "\n";
}
// The same in a loop of nothing else, so that all its turns run together.
$list_items = ['first' => 1, 'name' => 2, 'last' => 3];
$text_total = 0;
$place_total = 0;
for ($turn_index = 0; $turn_index < 100; $turn_index++) {
    foreach ($list_items as $item_key => $item_value) {
        if ($item_key === 'name') { continue; }
        $text_total += $item_value;
    }
}
$list_items = [4, 5, 6];
for ($turn_index = 0; $turn_index < 100; $turn_index++) {
    foreach ($list_items as $item_key => $item_value) {
        if ($item_key === 1) { continue; }
        $place_total += $item_value;
    }
}
echo $text_total, ' ', $place_total, ' ', $item_key, ' ', $item_value, "\n";
