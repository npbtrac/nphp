<?php
// Loops long enough for nphp's loop of whole numbers, with what it runs
// there since epic 19, story 2: checks of types that convert a value,
// comparisons of any two values, functions that give back a variable of
// their own, and calls by a name in the middle of a turn.
function give_text(string $given_label) { return $given_label; }
function give_whole(int $given_number) { return $given_number; }
function give_float(float $given_number): float { return $given_number; }
function give_either(int|string $given_value) { return $given_value; }
function give_flag(bool $given_flag) { return $given_flag; }
function join_twice($left_text) { $joined_text = $left_text . 'x'; $longer_text = $joined_text . $left_text; return $longer_text; }
function find_label($given_number): ?string { if ($given_number < 0) { return null; } return 'n' . $given_number; }
function choose_value($given_number) { return $given_number > 2 ? 'a' . $given_number : $given_number * 2; }
function round_half($given_number): int { return $given_number * 1.0; }
function add_first(int $given_number): int { return $given_number + 1; }
function add_second(int $given_number): int { return $given_number + 2; }
function add_text($given_number) { return $given_number . '!'; }
function show_kind($shown_value) {
    if ($shown_value === (int) $shown_value) { return 'int ' . $shown_value . ', '; }
    if ($shown_value === (float) $shown_value) { return 'float ' . $shown_value . ', '; }
    return ($shown_value === (string) $shown_value ? 'string ' : 'other ') . $shown_value . ', ';
}
function step_last($given_number) { $given_number++; return $given_number; }

$value_items = [0, 7, -7, 10, -10, 999, -999, 9999, -9999, 10000, -10000, 123456789012345, -5, '12', '-12', '0012', 3.0, -3.0, true, false, '1e3', ' 5', '5 '];
$value_count = count($value_items);
$joined_length = 0;
for ($turn_index = 0; $turn_index < 60; $turn_index++) {
    $given_value = $value_items[$turn_index % $value_count];
    $text_value = give_text($given_value);
    $whole_value = give_whole($given_value);
    $float_value = give_float($given_value);
    $either_value = give_either($given_value);
    $flag_value = give_flag($given_value);
    if ($text_value === $given_value) { $joined_length++; }
    if ($text_value == $given_value) { $joined_length++; }
    if ($whole_value === $float_value) { $joined_length = $joined_length + 100; }
    if ($whole_value == $float_value) { $joined_length = $joined_length + 1; }
    if ($flag_value === true) { $joined_length = $joined_length + 2; } else { $joined_length--; }
    if ($either_value !== $given_value) { $joined_length = $joined_length + 3; }
    echo show_kind($text_value), show_kind($whole_value), show_kind($float_value), show_kind($either_value), show_kind($flag_value), "\n";
}
echo $joined_length, "\n";

// The same steps on numbers of each length and sign.
$number_sum = 0;
$text_sum = '';
for ($turn_index = 0; $turn_index < 300; $turn_index++) {
    $given_number = ($turn_index - 150) * 71;
    $number_text = '' . $given_number;
    $number_sum = $number_sum + give_whole($number_text) + round_half($given_number / 1);
    if (give_text($given_number) === $number_text) { $number_sum++; }
    if (give_float($given_number) === $given_number * 1.0) { $number_sum++; }
    if (give_text($given_number) !== '-' . $given_number) { $number_sum = $number_sum + 2; }
    if ($turn_index % 40 === 0) { $text_sum = $text_sum . $number_text . '|' . join_twice($given_number) . '|' . $given_number . 'e' . -$given_number . "\n"; }
}
echo $number_sum, "\n", $text_sum;

// null, strings and numbers in turn, asked with === and == null.
$null_count = 0;
$same_count = 0;
for ($turn_index = -20; $turn_index < 20; $turn_index++) {
    $found_label = find_label($turn_index);
    $chosen_value = choose_value($turn_index);
    if ($found_label === null) { $null_count++; }
    if ($found_label == null) { $null_count++; }
    if ($chosen_value === null) { $null_count = $null_count + 100; }
    if ($chosen_value == 'a7') { $same_count++; }
    if ($chosen_value === '-40') { $same_count = $same_count + 10; }
    if ($chosen_value == '-40') { $same_count = $same_count + 20; }
    if ($found_label !== 'n3') { $same_count++; }
}
echo $null_count, ' ', $same_count, "\n";

// NAN is equal to nothing.
$equal_count = 0;
$float_items = [NAN, 1.5, INF, 1, 2.0];
for ($turn_index = 0; $turn_index < 25; $turn_index++) {
    $left_float = $float_items[$turn_index % 5];
    $right_float = $float_items[$turn_index % 4];
    if ($left_float === $right_float) { $equal_count++; }
    if ($left_float == $right_float) { $equal_count = $equal_count + 10; }
    if ($left_float != $right_float) { $equal_count = $equal_count + 100; }
    if ($left_float !== $right_float) { $equal_count = $equal_count + 1000; }
}
echo $equal_count, "\n";

// A call by a name in the middle of each turn, of functions that take and
// give other kinds of values in some of them.
$name_items = ['add_first', 'add_second', 'add_text', 'ADD_FIRST', 'step_last'];
$called_total = 0;
$called_text = '';
for ($outer_index = 0; $outer_index < 3; $outer_index++) {
    for ($turn_index = 0; $turn_index < 50; $turn_index++) {
        $given_number = $turn_index * 3 - 20;
        $function_name = $name_items[($turn_index + $outer_index) % 5];
        $scaled_number = $given_number * 4;
        $called_value = $function_name($given_number);
        $scaled_number = $scaled_number + $given_number * 2;
        $called_total = $called_total + $scaled_number;
        $called_total = $called_total + $turn_index;
        $scaled_number = $scaled_number - $turn_index;
        $called_total = $called_total + $scaled_number * 3;
        $half_number = $scaled_number / 2;
        if ($half_number === $scaled_number * 0.5) { $called_total++; }
        if ($called_value === $given_number + 1) { $called_total = $called_total + 5; }
        if ($turn_index === 49) { $called_text = $called_text . $called_value; }
    }
}
echo $called_total, ' ', $called_text, "\n";

// A function's own variable as a value: worked out once, read once.
$kept_number = 5;
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $first_sum = step_last($kept_number) + step_last($kept_number = $turn_index);
    $item_list = [step_last($turn_index), give_text($turn_index), join_twice(step_last($turn_index))];
    echo $first_sum, ' ', step_last(step_last($turn_index)) . step_last($turn_index), ' ', $item_list[0], $item_list[1], $item_list[2], ' ';
    step_last($turn_index);
}
echo "\n";

// What stops a turn, in the middle of such a loop.
for ($turn_index = 0; $turn_index < 30; $turn_index++) {
    $given_value = $turn_index === 21 ? 'some words' : $turn_index;
    $checked_sum = $turn_index + 5;
    $checked_sum = $checked_sum * 2;
    $checked_sum = $checked_sum + give_whole($given_value);
}
