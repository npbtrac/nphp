<?php
// Variables whose types change where nothing in the line names them: by a
// name that is only known when the script runs, by a function through
// $GLOBALS or global, by the error handler of a warning, by a reference,
// by extract and by a foreach by reference. Each is read right after, by
// code that would be shorter for a whole number.
function change_kept($error_level, $error_text) {
    $GLOBALS['kept_number'] = '70';
    return true;
}
function change_named($given_name, $new_value) {
    global $$given_name;
    $$given_name = $new_value;
}
function change_direct($new_value) {
    $GLOBALS['kept_number'] = $new_value;
    return 1;
}
function count_inside($start_number) {
    // The same in a function's own frame, with temporary values between.
    $kept_number = rand($start_number, $start_number);
    $found_name = 'kept' . '_number';
    $first_sum = $kept_number + 1;
    $$found_name = $kept_number . '5';
    $second_sum = $kept_number + 1;
    $$found_name = [$kept_number, 2];
    $third_count = count($$found_name);
    $kept_number = 4;
    $fourth_sum = $kept_number * 2 + $first_sum;
    unset($$found_name);
    return [$first_sum, $second_sum, $third_count, $fourth_sum, isset($kept_number)];
}
set_error_handler('change_kept');
$new_values = [3, 2.5, '12', null, true, [1, 2], 'text of a string', PHP_INT_MAX];
for ($turn_index = 0; $turn_index < 16; $turn_index++) {
    $new_value = $new_values[$turn_index % 8];
    $is_list = is_array($new_value);
    $kept_name = 'kept_number';

    // By its name, in this line's own frame.
    $kept_number = rand(5, 5);
    echo $kept_number + 1, ' ';
    $$kept_name = $new_value;
    echo gettype($kept_number), ' ', $is_list ? count($kept_number) : $kept_number . '|', ' ';
    if (is_numeric($kept_number)) {
        echo $kept_number + 1, ' ', $kept_number * 2, ' ', $kept_number <=> 4, ' ';
        $kept_number++;
        echo $kept_number, ' ', -$kept_number;
    }
    echo "\n";

    // By functions.
    $kept_number = rand(5, 5);
    change_named('kept_number', $new_value);
    var_dump($kept_number == 5, $kept_number);
    $kept_number = rand(5, 5);
    $given_sum = $kept_number + change_direct(is_numeric($new_value) ? $new_value : 8);
    var_dump($given_sum, $kept_number);
    $kept_number = rand(5, 5);
    change_direct($new_value);
    // Written over: what was there is let go of.
    $kept_number = rand(6, 6);
    echo $kept_number + 1, "\n";

    // By the handler of a warning: of a comparison, a step, a sum, a
    // string, a condition and an element.
    $kept_number = rand(5, 5);
    if ($missing_one > 3) { echo 'more '; }
    echo $kept_number + 1, ' ';
    $kept_number = rand(5, 5);
    $stepped_value = $missing_two++;
    echo $kept_number * 2, ' ';
    unset($missing_two);
    $kept_number = rand(5, 5);
    $missing_sum = $missing_one + 1;
    echo $kept_number - 1, ' ';
    $kept_number = rand(5, 5);
    $missing_text = "a $missing_one";
    echo $kept_number . $missing_text, ' ';
    $kept_number = rand(5, 5);
    if (!$missing_one) { $kept_number += 1; }
    echo $kept_number, ' ';
    $kept_number = rand(5, 5);
    $missing_item = $new_values[$turn_index + 8];
    echo $kept_number + 1, ' ';
    // The variable a warning's line writes, changed by its handler first.
    $kept_number = rand(5, 5);
    $kept_number = $missing_one + 1;
    echo $kept_number, "\n";

    // By a reference, extract and unset by name.
    $kept_number = rand(5, 5);
    $other_name = &$kept_number;
    $other_name = $new_value;
    var_dump($kept_number);
    unset($other_name);
    $kept_number = rand(5, 5);
    extract(['kept_number' => $new_value, 'turn_text' => 'extracted']);
    var_dump($kept_number, $turn_text);
    $kept_number = rand(5, 5);
    unset($$kept_name);
    var_dump(isset($kept_number));

    // By a loop by reference, over a list and over the variable itself.
    $kept_number = [rand(5, 5), 6, 7];
    $total_number = rand(0, 0);
    foreach ($kept_number as $item_key => &$item_value) {
        $item_value = $item_key == 1 || !is_int($item_value) ? $new_value : $item_value + 1;
        $total_number += is_numeric($item_value) ? $item_value : 1;
        if ($item_key == 0) { $kept_number[2] = 'changed'; }
    }
    unset($item_value);
    var_dump($total_number, $kept_number);
    $kept_number = rand(5, 5);
    foreach ([1, $new_value] as $kept_number) {
        echo gettype($kept_number), ' ';
    }
    echo gettype($kept_number), "\n";
    foreach (count_inside($turn_index) as $inside_value) {
        var_dump($inside_value);
    }
}
