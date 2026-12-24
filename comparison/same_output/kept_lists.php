<?php
// Short arrays written in the script and changed after: nphp fills the
// list a variable, or a function's own variable, has from before instead
// of copying the array. Nothing may stay in it from the time before, and
// an array someone else reads may not change.

function name_kind($shown_value) {
    if ($shown_value === null) {
        return 'null';
    }
    if ($shown_value === (int) $shown_value) {
        return 'int ' . $shown_value;
    }
    if ($shown_value === (bool) $shown_value) {
        return 'bool ' . $shown_value;
    }
    return 'other ' . $shown_value;
}

function show_list($shown_name, $shown_list, $last_key = 7) {
    echo $shown_name, ':', count($shown_list);
    for ($shown_key = 0; $shown_key <= $last_key; $shown_key++) {
        if (isset($shown_list[$shown_key])) {
            echo ' ', $shown_key, '=', name_kind($shown_list[$shown_key]);
        }
    }
    echo "\n";
}

function add_default($added_value, $own_list = [1, 2]) {
    $own_list[] = $added_value;
    return count($own_list) + $own_list[2];
}

function give_default($added_value, $own_list = [1, 'two', 3.5, null, true]) {
    $own_list[] = $added_value;
    return $own_list;
}

function write_literal($added_value) {
    $own_list = [7, 8, 9];
    if ($added_value % 2 === 0) {
        $own_list[1] = 'x' . $added_value;
    }
    $own_list[] = $added_value;
    return $own_list[1] . '/' . $own_list[3];
}

function nest_literal($added_value) {
    $own_list = [[1, 2], [3]];
    $own_list[0][] = $added_value;
    return count($own_list[0]) + count($own_list) + $own_list[0][2];
}

function name_keys($added_value, $own_items = ['a' => 1, 'b' => 2]) {
    $own_items['c'] = $added_value;
    return count($own_items) + $own_items['c'];
}

function skip_keys($added_value, $own_items = [5 => 1]) {
    $own_items[] = $added_value;
    return $own_items[6];
}

$kept_items = [];
$sum_total = 0;
for ($turn_index = 0; $turn_index < 40; $turn_index++) {
    $sum_total += add_default($turn_index);
    $sum_total += nest_literal($turn_index) + name_keys($turn_index) + skip_keys($turn_index);
    $given_list = give_default($turn_index);
    if ($turn_index % 13 === 0) {
        $kept_items[] = $given_list;
        echo write_literal($turn_index), "\n";
    }
}
echo $sum_total, "\n";
for ($kept_index = 0; $kept_index < count($kept_items); $kept_index++) {
    show_list('given', $kept_items[$kept_index]);
}

// The same in a loop of the script's own, with another variable that
// shares the list, or a value of it.
$shared_list = [0];
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $step_list = [1, 'two'];
    $step_list[] = $turn_index;
    if ($turn_index === 5) {
        $shared_list = $step_list;
    }
    $step_list[0] = 'changed';
}
show_list('shared', $shared_list);
show_list('step', $step_list);

// A list that grew far, then a longer one and an empty one written.
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $grown_list = [1, 2, 3];
    for ($inner_index = 0; $inner_index < 200; $inner_index++) {
        $grown_list[] = $inner_index;
    }
    echo count($grown_list), ' ';
    $grown_list = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
    $grown_list[] = 11;
    echo count($grown_list), ' ', $grown_list[9], ' ';
    $grown_list = [];
    $grown_list[] = 'first';
    echo $grown_list[0], ' ', count($grown_list), "\n";
}

// Places left out, and the key that comes next, as in the new array.
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $gap_list = [4, 5, 6];
    unset($gap_list[2]);
    $gap_list[] = 'after';
    show_list('gap', $gap_list);
}

// The list read while it is written again from itself.
$self_list = [1, 2];
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $self_list = [1, 2];
    $self_list[] = $self_list;
    echo count($self_list), count($self_list[2]), $self_list[2][1], "\n";
}
