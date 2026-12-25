<?php
// `[$tens, $ones] = split_number($number)`: a list that takes apart the
// array a small function makes, whose values nphp gives the variables as
// they are worked out; and each list and function for which it must
// make the array after all.
function split_number($whole_number) { $ones_digit = $whole_number % 10; return [($whole_number - $ones_digit) / 10, $ones_digit]; }
function find_range($middle_number) { return ['low' => $middle_number - 1, 'high' => $middle_number + 1]; }
function make_pair($left_value, $right_value) { return [$left_value, $right_value]; }
function make_named($left_value) { return [$left_value, 'name', $left_value . 'x']; }
function make_unset($left_value) { return [$missing_value, $left_value]; }
function make_nested($left_value) { return [$left_value, [$left_value + 1, 2]]; }
function make_either($left_value) { if ($left_value > 5) { return [$left_value, 1]; } return [0, $left_value]; }
function make_text($left_value) { return ['a' . $left_value, 'b' . $left_value, $left_value]; }
$total_number = 0;
for ($turn_index = 95; $turn_index < 105; $turn_index++) {
    [$tens_digit, $ones_digit] = split_number($turn_index);
    ['low' => $low_number, 'high' => $high_number] = find_range($turn_index);
    ['high' => $only_high] = find_range($turn_index);
    [, $only_ones] = split_number($turn_index);
    echo $tens_digit, ' ', $ones_digit, ' ', $low_number, ' ', $high_number, ' ', $only_high, ' ', $only_ones, "\n";
}
$first_value = 1; $second_value = 2;
[$second_value, $first_value] = make_pair($first_value, $second_value);
echo $first_value, $second_value, "\n";
[$first_value, $first_value] = make_pair(7, 8);
echo $first_value, "\n";
[$named_one, $named_two, $named_three] = make_named(4);
echo $named_one, $named_two, $named_three, "\n";
[$text_one, $text_two] = make_text(4);
$text_one .= 'more';
echo $text_one, $text_two, "\n";
[1 => $second_only] = make_pair(5, 6);
echo $second_only, "\n";
[$unset_one, $unset_two] = make_unset(3);
echo $unset_one ?? 'null', $unset_two, "\n";
[, $unset_three] = make_unset(3);
echo $unset_three, "\n";
[$nested_one, [$nested_two, $nested_three]] = make_nested(3);
echo $nested_one, $nested_two, $nested_three, "\n";
[$either_one, $either_two] = make_either(9);
echo $either_one, $either_two, "\n";
[$either_one, $either_two] = make_either(2);
echo $either_one, $either_two, "\n";
[$pair_one, $pair_two, $pair_three] = make_pair(1, 2);
echo $pair_one, $pair_two, $pair_three ?? 'none', "\n";
['none' => $missing_key] = find_range(3);
echo $missing_key ?? 'none', "\n";
$kept_pair = [$copy_one, $copy_two] = make_pair(3, 4);
echo $copy_one, $copy_two, count($kept_pair), "\n";
$element_list = [0, 0];
[$element_list[1], $element_list[0]] = make_pair(3, 4);
echo $element_list[0], $element_list[1], "\n";
$key_number = 1;
[$key_number => $by_variable] = make_pair(3, 4);
echo $by_variable, "\n";
[$self_one, $self_two] = make_pair($self_two ?? 5, $self_one ?? 6);
echo $self_one, $self_two, "\n";
[$self_one, $self_two] = make_pair($self_two, $self_one);
echo $self_one, $self_two, "\n";
