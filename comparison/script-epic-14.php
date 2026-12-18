<?php
// Everything epic 14 built, in a loop of 1,000,000 turns: functions
// declared and called, return of every type, a function's own variables,
// parameters that are copies, and functions that call themselves and each
// other. Every value comes from rand(), so no call can use what another
// worked out. Totals that must be the same are counted in two ways and
// printed in pairs. Floats are eighths, so their sums are exact.
$whole_total = 0;
$whole_check = 0;
$type_total = 0.5;
$type_check = 0.5;
$name_total = 0;
$name_check = 0;
$copy_total = 0;
$copy_check = 0;
$deep_total = 0;
$deep_check = 0;
$inner_total = 0;
$inner_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    // Whole numbers: no parameter, one, two and three; a call in a call.
    $left_number = rand(-1000, 1000);
    $right_number = rand(1, 1000);
    $whole_total = $whole_total + add_two($left_number, $right_number)
        + double_number($left_number) + read_seven()
        + add_three($left_number, $right_number, add_two(1, $right_number));
    $whole_check = $whole_check + $left_number * 4 + $right_number * 3 + 8;

    // Results of every type: float, string, true and false, null.
    $eighths = rand(-8000, 8000) / 8;
    $scale_number = rand(1, 4);
    $scaled_float = scale_float($eighths, $scale_number);
    $label_text = make_label($right_number);
    $type_total = $type_total + $scaled_float;
    $type_check = $type_check + $eighths * $scale_number;
    if (check_even($right_number) === ($right_number % 2 == 0)) { $type_total++; }
    if (give_nothing($right_number) === null) { $type_total++; }
    if (stop_early() === null) { $type_total++; }
    $type_check = $type_check + 3;

    // Names in mixed case, a call above its declaration, extra values
    // worked out and dropped, values worked out from left to right.
    $name_total = $name_total + Add_Two($right_number, 1) + ADD_TWO(2, $left_number, rand(0, 9));
    $name_total = $name_total + keep_first($right_number, count_call($name_check), $label_text);
    $name_check = $name_check + $right_number * 2 + $left_number + 3;

    // A parameter is a copy; a function's variables are its own.
    $copied_number = rand(0, 100);
    $changed_number = change_copy($copied_number);
    $copy_total = $copy_total + $copied_number + $changed_number;
    $copy_check = $copy_check + $copied_number * 2 + 5;

    // Functions that call themselves and each other.
    $depth_number = rand(0, 12);
    $deep_total = $deep_total + sum_down($depth_number) + is_even_number($depth_number);
    $deep_check = $deep_check + $depth_number * ($depth_number + 1) / 2 + ($depth_number % 2 == 0);

    // return from inside if, while and for.
    $search_number = rand(0, 9);
    $inner_total = $inner_total + find_in_loop($search_number) + pick_branch($search_number);
    $inner_check = $inner_check + $search_number + $search_number % 3;


    // echo with a call in it.
    $turn_count++;
    echo make_label($left_number), ' ', $scaled_float, "\n";
}

function add_two($first_number, $second_number) {
    return $first_number + $second_number;
}
function add_three($first_number, $second_number, $third_number) {
    return $first_number + $second_number + $third_number;
}
function double_number($some_number) {
    return $some_number * 2;
}
function read_seven() {
    return 7;
}
function scale_float($float_value, $scale_number) {
    $scaled_value = $float_value * $scale_number;
    return $scaled_value;
}
function make_label($some_number) {
    return 'n' . $some_number;
}
function check_even($some_number) {
    return $some_number % 2 == 0;
}
function give_nothing($some_number) {
    $unused_number = $some_number + 1;
}
function stop_early() {
    return;
}
function keep_first($first_number, $second_number) {
    return $first_number;
}
function count_call($call_count) {
    return $call_count + 1;
}
function change_copy($copied_number) {
    $copied_number = $copied_number + 5;
    $copy_total = 1000;
    return $copied_number;
}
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
function pick_branch($search_number) {
    if ($search_number % 3 == 0) {
        return 0;
    } elseif ($search_number % 3 == 1) {
        return 1;
    }
    return 2;
}
?>

totals
<?php
echo $whole_total, ' ', $whole_check, "\n";
echo $type_total, ' ', $type_check, "\n";
echo $name_total, ' ', $name_check, "\n";
echo $copy_total, ' ', $copy_check, "\n";
echo $deep_total, ' ', $deep_check, "\n";
echo $inner_total, ' ', $inner_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
