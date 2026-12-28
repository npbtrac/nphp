<?php
// The array's own pointer past the end, when the places of the elements
// taken out are closed up: PHP leaves it at its number, so elements added
// later come before it, until one is at it.
function show_pointer($label, $items) {
    echo $label, ': ', key($items) ?? 'null', ' ', current($items) === false ? 'false' : current($items), ' of';
    foreach ($items as $item_key => $item_value) { echo ' ', $item_key, '=', $item_value; }
    echo "\n";
}

// A list that becomes a table.
foreach ([[0], [1], [0, 1], [], [2]] as $taken_keys) {
    foreach (['x', 1, -5, 90] as $new_key) {
        $item_list = [10, 20, 30, 40];
        foreach ($taken_keys as $taken_key) { unset($item_list[$taken_key]); }
        end($item_list);
        next($item_list);
        $item_list[$new_key] = 'new';
        show_pointer('list ' . $new_key, $item_list);
        for ($turn = 0; $turn < 3; $turn++) {
            $item_list['later' . $turn] = $turn;
            echo key($item_list) ?? 'null', ' ';
        }
        echo next($item_list) === false ? 'false' : 'more', ' ', key($item_list) ?? 'null', "\n";
    }
}

// Past the end, `next` and `prev` leave the pointer where it is.
$item_list = [1, 2, 3, 4];
unset($item_list[0], $item_list[2]);
end($item_list);
next($item_list);
$item_list['x'] = 5;
echo next($item_list) === false ? 'false' : 'more', prev($item_list) === false ? 'false' : 'more', "\n";
$item_list['y'] = 6;
echo key($item_list) ?? 'null', "\n";
$item_list['z'] = 7;
echo key($item_list) ?? 'null', ' ', next($item_list) === false ? 'false' : 'more', "\n";

// Tables whose room is full in PHP, 8 and 16 places, and one whose isn't.
foreach ([8, 16, 5] as $item_count) {
    $item_table = [];
    for ($number = 0; $number < $item_count; $number++) { $item_table['k' . $number] = $number; }
    unset($item_table['k1'], $item_table['k3']);
    end($item_table);
    next($item_table);
    for ($turn = 0; $turn < 4; $turn++) {
        $item_table['new' . $turn] = $turn;
        echo key($item_table) ?? 'null', ' ';
    }
    show_pointer('table of ' . $item_count, $item_table);
}

// A shared array is copied before `prev`, and before an element is taken
// out, found or not; the copy's pointer is at the start again.
$first_list = [1, 2, 3];
end($first_list);
next($first_list);
$second_list = $first_list;
unset($second_list[9]);
echo key($first_list) ?? 'null', ' ', key($second_list) ?? 'null', "\n";
$third_list = $first_list;
prev($third_list);
echo key($third_list) ?? 'null', ' ';
$third_list['x'] = 4;
echo key($third_list) ?? 'null', ' ', key($first_list) ?? 'null', "\n";
$fourth_list = $first_list;
echo next($fourth_list), ' ', key($fourth_list), ' ', key($first_list) ?? 'null', "\n";
function take_missing($items) { unset($items['none']); return key($items) ?? 'null'; }
echo take_missing($first_list), ' ', key($first_list) ?? 'null', "\n";
eval('$fifth_list = [1, 2, 3]; unset($fifth_list[1]); end($fifth_list); next($fifth_list); $fifth_list["x"] = 1; echo key($fifth_list) ?? "null", "\n";');
