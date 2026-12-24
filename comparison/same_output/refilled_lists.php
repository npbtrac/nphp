<?php
// Lists written in the script that a variable or a copied function's
// parameter gets again and again, and what is added to them (epic 19):
// nphp must print exactly what PHP 8.5.13 prints, in both modes.
function show_list($shown_list) {
    echo count($shown_list), ':';
    for ($place_index = 0; $place_index < 12; $place_index++) {
        if (isset($shown_list[$place_index])) {
            echo ' ', $place_index, '=', $shown_list[$place_index] === (array) $shown_list[$place_index]
                ? 'list ' . count($shown_list[$place_index]) : $shown_list[$place_index];
        }
    }
    echo "\n";
    return $shown_list;
}
function add_pair($some_value, $number_pair = [1, -2]) {
    $number_pair[] = $some_value;
    return $number_pair;
}
function add_kinds($some_value, $kind_list = [null, true, 1.5, PHP_INT_MAX]) {
    $kind_list[] = $some_value;
    $kind_list[1] = $some_value;
    return $kind_list;
}
function add_big($some_value, $kind_list = [9000000000, false, -9000000000]) {
    $kind_list[] = $some_value;
    $kind_list[] = $some_value;
    return $kind_list[0] . $kind_list[2] . count($kind_list) . $kind_list[4];
}
function add_texts($some_value, $text_list = ['a', 'b']) {
    $text_list[0] = $some_value;
    $text_list[] = $some_value;
    return $text_list[2];
}
function add_long($some_value, $long_list = [1, 2, 3, 4, 5, 6]) {
    $long_list[] = $some_value;
    return count($long_list) + $long_list[5];
}
function take_last($some_value, $short_list = [7, 8, 9]) {
    unset($short_list[2]);
    $short_list[] = $some_value;
    return $short_list;
}
function fill_many($some_value, $many_list = [0]) {
    $many_list[] = $some_value; $many_list[] = $some_value; $many_list[] = $some_value;
    $many_list[] = $some_value; $many_list[] = $some_value; $many_list[] = $some_value;
    $many_list[] = $some_value; $many_list[] = $some_value; $many_list[] = $some_value;
    return $many_list[9] . count($many_list);
}
$given_values = [5, 'text', 2.5, null, [1, 2, 3], 'long text of more than sixteen bytes', true, -1];
$kept_list = [];
for ($turn_index = 0; $turn_index < 16; $turn_index++) {
    $given_value = $given_values[$turn_index % 8];
    if ($turn_index % 5 == 0) {
        $kept_list = add_pair($given_value);
    } else {
        show_list(add_pair($given_value));
    }
    show_list($kept_list);
    show_list(add_kinds($given_value));
    show_list(take_last($given_value));
    if ($given_value !== (array) $given_value) {
        echo add_big($given_value), ' ', add_texts('t' . $turn_index), ' ', add_texts($given_value), ' ',
            add_long($given_value), ' ', fill_many($given_value), "\n";
    }
    // A variable of the script: shared, then changed.
    $own_list = [3, 4];
    if ($turn_index % 3 == 0) {
        $other_list = $own_list;
    }
    $own_list[] = $given_value;
    if ($turn_index % 4 == 1) {
        $other_list = $own_list;
    }
    $own_list[0] = $turn_index;
    show_list($own_list);
    show_list($other_list);
    $own_list = [];
    $own_list[] = $turn_index;
    show_list($own_list);
}
