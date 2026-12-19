<?php
// One part of script-epic-14.php alone, in its loop of 1,000,000 turns:
// calls with no parameter up to three, and a call in a call. The
// numbers are in dev-docs/08-benchmarks.md; comparison/compare_parts.py
// measures them.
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
    $turn_count++;
    // Whole numbers: no parameter, one, two and three; a call in a call.
    $left_number = rand(-1000, 1000);
    $right_number = rand(1, 1000);
    $whole_total = $whole_total + add_two($left_number, $right_number)
        + double_number($left_number) + read_seven()
        + add_three($left_number, $right_number, add_two(1, $right_number));
    $whole_check = $whole_check + $left_number * 4 + $right_number * 3 + 8;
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
