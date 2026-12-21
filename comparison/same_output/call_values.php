<?php
// Values that move through calls, and `true` and `false` in sums, in
// both modes (improvement 14.3): a value written and then copied at
// once, constants that are not strings returned and passed, and
// booleans added to, taken from and multiplied by whole numbers.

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

function give_constant($kind_number) {
    if ($kind_number == 0) {
        return null;
    }
    if ($kind_number == 1) {
        return 1.5;
    }
    if ($kind_number == 2) {
        return -0.0;
    }
    if ($kind_number == 3) {
        return 'text';
    }
    return false;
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
    return $shown_value;
}

function show_three($first_value, $second_value, $third_value) {
    show_value($first_value);
    show_value($second_value);
    show_value($third_value);
}

function pass_along($passed_value, $depth_number) {
    if ($depth_number == 0) {
        return $passed_value;
    }
    return pass_along($passed_value, $depth_number - 1);
}

function read_unset($depth_number) {
    if ($depth_number > 0) {
        return read_unset($depth_number - 1);
    }
    return $never_set;
}

$deep_total = 0;
$even_total = 0;
for ($depth_number = 0; $depth_number <= 12; $depth_number++) {
    $deep_total = $deep_total + sum_down($depth_number) + is_even_number($depth_number);
    $even_total = $even_total + ($depth_number % 2 == 0) - is_odd_number($depth_number);
}
echo $deep_total, ' ', $even_total, "\n";

// Booleans with whole numbers, and with each other.
$true_value = true;
$false_value = false;
$whole_number = 7;
show_three($whole_number + $true_value, $true_value + $whole_number, $whole_number - $true_value);
show_three($true_value - $whole_number, $whole_number * $false_value, $true_value * $true_value);
show_three($true_value + $false_value, $false_value - $true_value, $false_value * $whole_number);
// Past the whole numbers: a float.
$largest_number = PHP_INT_MAX;
$smallest_number = PHP_INT_MIN;
show_value($largest_number + $true_value); show_value($smallest_number - $true_value);
show_value($true_value + $largest_number); show_value($largest_number * ($true_value + $true_value));
// A float and a boolean, and the other operators.
$float_value = 2.5;
show_three($float_value + $true_value, $true_value * $float_value, $true_value / $true_value);
show_value($whole_number % ($true_value + $true_value)); show_value($true_value - $float_value);
show_value(($whole_number > 3) * ($whole_number - 3)); show_value(($whole_number < 3) * ($whole_number - 3));

// Constants that are not strings, returned, passed and assigned.
for ($kind_number = 0; $kind_number <= 4; $kind_number++) {
    $given_value = give_constant($kind_number);
    show_value($given_value);
    show_value(pass_along($given_value, 3));
}
show_three(pass_along(true, 2), pass_along(null, 2), pass_along(0.25, 2)); show_value(pass_along(-3, 2));
show_value(false);
show_value(1e100);
$changed_value = 'a string first';
$changed_value = true;
show_value($changed_value);
$changed_value = 'another string';
$changed_value = 2.75;
show_value($changed_value);
$changed_value = 'last string';
$changed_value = null;
show_value($changed_value);

// A value written, then copied at once, in a chain of calls.
$chain_total = 0;
for ($turn_index = 0; $turn_index < 50; $turn_index++) {
    $chain_total = $chain_total + pass_along($turn_index * 2 - 1, $turn_index % 7);
}
echo $chain_total, "\n";

// A variable read before it has a value, deep in calls.
show_value(read_unset(4));
