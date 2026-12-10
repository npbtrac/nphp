<?php
// Functions written in PHP: declaring, calling, parameters and their own variables.
print_line('called above its declaration');
function print_line($line_text) {
    echo $line_text, "\n";
}
function print_nothing() {
}
function print_pair($first_value, $second_value) {
    echo $first_value, '|', $second_value, "\n";
}
function print_five($first_value, $second_value, $third_value, $fourth_value, $fifth_value) {
    echo $first_value . $second_value . $third_value . $fourth_value . $fifth_value, "\n";
}
// Upper and lower case do not matter in a function's name.
PRINT_LINE('upper case');
Print_Pair(1, 'mixed case');
print_nothing();
print_five(1, 2.5, 'three', true, null);
print_pair(-0.0, 1e100);

// A function sees only its own variables, and a parameter is a copy.
function change_count($item_count) {
    $item_count = $item_count + 100;
    $other_name = 'inside';
    echo $item_count, ' ', $other_name, "\n";
}
$item_count = 5;
$other_name = 'outside';
change_count($item_count);
echo $item_count, ' ', $other_name, "\n";
function count_down($loop_count) {
    while ($loop_count > 0) {
        echo $loop_count;
        $loop_count--;
    }
    for ($step_index = 0; $step_index < 3; $step_index++) {
        if ($step_index == 1) {
            echo 'one';
        } else {
            echo '.';
        }
    }
    echo "\n";
}
count_down(4);
$step_index = 'kept';
count_down(2);
echo $step_index, "\n";

// A string passed to a function stays the caller's too.
function join_twice($text_value) {
    $text_value = $text_value . $text_value;
    echo $text_value, "\n";
}
$long_text = 'a long string that is shared between caller and callee';
join_twice($long_text);
echo $long_text, "\n";
join_twice('x' . 1);

// More values than parameters: all are worked out, the extra ones dropped.
function make_noise($noise_text) {
    echo 'noise: ', $noise_text, "\n";
}
print_pair(1, 2, make_noise('third'), make_noise('fourth'));
print_nothing(make_noise('dropped'));

// Values are worked out from left to right, and a variable is read when it is passed.
$a = 1;
print_pair($a, $a = 7);
print_pair($a++, $a);
print_pair(make_noise('left'), make_noise('right'));

// A function that ends with no return gives null.
if (print_nothing() === null) {
    echo "null\n";
}
echo 'a' . print_nothing() . 'b', "\n";
$nothing_value = print_nothing();
echo $nothing_value === null, "\n";

// Calls inside calls, and a function calling others.
function print_both($first_value, $second_value) {
    print_line($first_value);
    print_pair($second_value, print_nothing());
}
print_both('first', 'second');
print_pair(print_line('inner'), print_line('other'));

// return gives a value, or null with none, and ends the call at any depth.
function add_two($first_number, $second_number) {
    return $first_number + $second_number;
}
function give_nothing() {
    return;
}
function describe_number($number_value) {
    if ($number_value < 0) {
        return 'negative';
    } elseif ($number_value == 0) {
        return 'zero';
    }
    $step_count = 0;
    while (true) {
        for ($digit_index = 0; $digit_index < 10; $digit_index++) {
            if ($step_count * 10 + $digit_index == $number_value) {
                return 'found after ' . $step_count . ' turns';
            }
        }
        $step_count++;
    }
    return 'never';
}
echo add_two(2, 3), ' ', add_two(0.5, '1.25'), ' ', add_two(9223372036854775807, 1), "\n";
echo give_nothing() === null, ' ', describe_number(-3), ' ', describe_number(0), ' ', describe_number(42), "\n";
$total_value = 0;
for ($i = 0; $i < 100; $i++) {
    $total_value = add_two($total_value, $i);
}
echo $total_value, ' ', add_two(1, 2) * add_two(3, 4), ' ', add_two(add_two(1, 2), add_two(3, 4)), "\n";

// A string given back stays the caller's after the function ends.
function name_item($item_number) {
    $item_name = 'item ' . $item_number;
    return $item_name;
}
function give_back($given_value) {
    return $given_value;
}
$first_name = name_item(1);
$second_name = give_back($first_name);
$first_name = 'changed';
echo $first_name, ' ', $second_name, ' ', give_back($second_name . '!'), ' ', give_back(true), give_back(null), "\n";

// A function that gives a whole number on one call and a string on the next.
function describe_count($item_count) {
    if ($item_count > 1) {
        return $item_count . ' items';
    }
    return $item_count;
}
echo describe_count(1) + 1, ' ', describe_count(3), "\n";

// A function that calls itself, and two that call each other: each call has its own variables.
function compute_factorial($number_value) {
    if ($number_value <= 1) {
        return 1;
    }
    $smaller_result = compute_factorial($number_value - 1);
    return $number_value * $smaller_result;
}
function compute_fibonacci($number_value) {
    if ($number_value < 2) {
        return $number_value;
    }
    return compute_fibonacci($number_value - 1) + compute_fibonacci($number_value - 2);
}
function is_even_count($count_value) {
    if ($count_value == 0) {
        return true;
    }
    return is_odd_count($count_value - 1);
}
function is_odd_count($count_value) {
    if ($count_value == 0) {
        return false;
    }
    return is_even_count($count_value - 1);
}
function sum_down($count_value) {
    if ($count_value == 0) {
        return 0;
    }
    return $count_value + sum_down($count_value - 1);
}
echo compute_factorial(10), ' ', compute_factorial(25), ' ', compute_fibonacci(20), "\n";
echo is_even_count(10), ' ', is_odd_count(7), ' ', is_even_count(7) === false, ' ', sum_down(50000), "\n";

// Functions in an included file exist once its include has run.
if (true) {
    include 'function_helpers.inc';
}
echo format_price(10), ' ', Scale_Price(2, 0.25), "\n";

// An include inside a function gives the file that function's variables.
function show_view($view_title) {
    $view_count = 1;
    include 'function_view.inc';
    include 'function_view.inc';
    return $view_count . ' ' . $view_note;
}
echo show_view('first'), "\n";
echo show_view('second'), "\n";
$view_title = 'script';
$view_count = 100;
include 'function_view.inc';
echo $view_count, ' ', $view_note, "\n";
