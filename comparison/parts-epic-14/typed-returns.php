<?php
// One part of script-epic-14.php alone, in its loop of 1,000,000 turns:
// return of a float, a string, true, false and null. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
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
    // Values the other parts give it in the whole script.
    $right_number = rand(1, 1000);
    $turn_count++;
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
