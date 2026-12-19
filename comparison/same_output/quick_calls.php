<?php
// Improvement 14.2: the usual call in a few steps (a frame kept from a
// call of another function, of another size), `$name = <number>;` with
// the test of its loop known when reading, loops of few turns, and the
// last turn of a loop counted by the `if` at its end.
function sum_down($depth_number) {
    if ($depth_number <= 0) {
        return 0;
    }
    return $depth_number + sum_down($depth_number - 1);
}
function is_even_number($depth_number) {
    if ($depth_number == 0) {
        return true;
    }
    return is_odd_number($depth_number - 1);
}
function is_odd_number($depth_number) {
    if ($depth_number == 0) {
        return false;
    }
    return is_even_number($depth_number - 1);
}
function add_many($first_number, $second_number, $third_number) {
    $fourth_number = $first_number + $second_number;
    $fifth_number = $fourth_number + $third_number;
    return $fifth_number;
}
function show_value($given_value) {
    return 'v' . $given_value;
}
function find_in_loop($search_number) {
    for ($loop_index = 0; $loop_index < 10; $loop_index++) {
        $while_index = 0;
        while ($while_index < 1) {
            if ($loop_index == $search_number) {
                return $loop_index;
            }
            $while_index++;
        }
    }
    return -1;
}
function count_short($limit_kind) {
    $found_count = 0;
    for ($loop_index = 0; $loop_index < 3; $loop_index++) {
        if ($loop_index == $limit_kind) {
            $found_count++;
        }
    }
    $other_index = 5;
    while ($other_index < 4) {
        $found_count = $found_count + 100;
        $other_index++;
    }
    $other_index = 4;
    while ($other_index < 4) {
        $found_count = $found_count + 1000;
        $other_index++;
    }
    $other_index = 3;
    while ($other_index < 4) {
        if ($other_index == $limit_kind) {
            $found_count = $found_count + 10;
        }
        $other_index++;
    }
    return $found_count;
}
function change_type($change_kind) {
    $found_count = 0;
    for ($loop_index = 0; $loop_index < 2; $loop_index++) {
        if ($loop_index == 7) {
            $found_count++;
        }
        if ($change_kind == 1) {
            $loop_index = 1.5;
        } elseif ($change_kind == 2) {
            $loop_index = '1';
        }
    }
    return $found_count . ' ' . $loop_index;
}
$turn_total = 0;
for ($turn_index = 0; $turn_index < 40; $turn_index++) {
    $depth_number = $turn_index % 13;
    $turn_total = $turn_total + sum_down($depth_number);
    echo sum_down($depth_number), ' ', is_even_number($depth_number) ? 'even' : 'odd', ' ';
    echo add_many($depth_number, 2, 3), ' ', show_value($depth_number), ' ';
    echo find_in_loop($depth_number), ' ', count_short($turn_index % 5), "\n";
}
echo $turn_total, "\n";
echo change_type(0), ' ', change_type(1), ' ', change_type(2), "\n";
// Values of other types, through the same calls.
echo sum_down(3.5), ' ', sum_down('4'), ' ', sum_down(true), ' ', add_many('1', 2.5, true), "\n";
echo show_value(1.25), ' ', show_value(null), ' ', show_value(false), "\n";
// A value with none: PHP's warning, then the call with `null`.
echo sum_down($missing_value), "\n";
echo add_many(1, $other_missing, 3), "\n";
// Deep, but within the limits.
echo sum_down(5000), ' ', is_even_number(3001) ? 'even' : 'odd', "\n";
