<?php
// Calls of small functions of whole numbers (improvement 14.3), in both
// modes: interpreter mode runs them in a few steps and goes back to its
// usual way at once for anything else (a float, a string, `true`, a sum
// past the largest whole number, a variable with no value, calls deeper
// than it keeps), and compiled code keeps a value in a register for the
// next step. Every answer is PHP's.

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

function count_steps($first_number, $second_number) {
    if ($first_number <= 0) {
        return $second_number;
    }
    return count_steps($first_number - 1, $second_number + 2);
}

function big_sum($depth_number) {
    if ($depth_number <= 0) {
        return 9223372036854775000;
    }
    return $depth_number + big_sum($depth_number - 1);
}

function low_sum($depth_number) {
    if ($depth_number <= 0) {
        return -9223372036854775000;
    }
    return low_sum($depth_number - 1) + -$depth_number;
}

function give_missing($depth_number) {
    if ($depth_number <= 0) {
        return $missing_value;
    }
    return give_missing($depth_number - 1);
}

function call_written($depth_number) {
    if ($depth_number > 3) {
        return $depth_number;
    }
    return call_written(4) + $depth_number;
}

function pick_side($depth_number) {
    if ($depth_number != 5) {
        return pick_side(5) + 1;
    }
    return 100;
}

function check_range($depth_number) {
    if ($depth_number < 3) {
        return 1;
    }
    if ($depth_number >= 10) {
        return 2;
    }
    if ($depth_number > 7) {
        return 3;
    }
    return 4;
}

function mix_values($depth_number) {
    $first_part = $depth_number - 3;
    $second_part = 10 - $first_part;
    $third_part = $second_part + $depth_number;
    $fourth_part = $third_part - $second_part;
    return $fourth_part + $first_part;
}

function show_value($shown_value) {
    if ($shown_value === null) {
        echo 'null';
    } elseif ($shown_value === true) {
        echo 'true';
    } elseif ($shown_value === false) {
        echo 'false';
    } else {
        echo $shown_value;
    }
    echo "\n";
}

// Whole numbers: the usual case.
for ($depth_index = -2; $depth_index <= 12; $depth_index++) {
    echo sum_down($depth_index), ' ';
    show_value(is_even_number($depth_index < 0 ? 0 : $depth_index));
}
show_value(count_steps(6, 1));
show_value(count_steps(0, 1.5));
show_value(call_written(1));
show_value(pick_side(0));
for ($depth_index = 0; $depth_index < 12; $depth_index += 2) {
    echo check_range($depth_index), mix_values($depth_index), ' ';
}
echo "\n";
// Deeper than one run of light calls goes.
show_value(sum_down(5000));
show_value(is_even_number(4999));
show_value(count_steps(4500, 0));
// Values that are not whole numbers, at the start and on the way.
show_value(sum_down(5.5));
show_value(sum_down(true));
show_value(sum_down(null));
show_value(sum_down('7'));
show_value(sum_down('7.5'));
show_value(is_even_number(4.0));
show_value(count_steps(3, '4'));
// Sums past the largest and the smallest whole numbers, deep in.
show_value(big_sum(100));
show_value(big_sum(2));
show_value(low_sum(100));
// A variable with no value, at the deepest call.
show_value(give_missing(3));
// Arithmetic that passes the largest whole number in compiled code.
$large_number = PHP_INT_MAX - 2;
show_value(mix_values($large_number));
show_value(mix_values(PHP_INT_MIN + 1));
show_value(mix_values(2.5));
