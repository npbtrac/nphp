<?php
// One part of script-epic-14.php alone, in its loop of 1,000,000 turns:
// names in another case, a call above its declaration, extra values
// dropped. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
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
    $left_number = rand(-1000, 1000);
    $right_number = rand(1, 1000);
    $label_text = make_label($right_number);
    $turn_count++;
    // Names in mixed case, a call above its declaration, extra values
    // worked out and dropped, values worked out from left to right.
    $name_total = $name_total + Add_Two($right_number, 1) + ADD_TWO(2, $left_number, rand(0, 9));
    $name_total = $name_total + keep_first($right_number, count_call($name_check), $label_text);
    $name_check = $name_check + $right_number * 2 + $left_number + 3;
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
