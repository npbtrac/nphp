<?php
// Arrays the script has just written (`$pair = [$left, 2]`), read where
// nphp knows what they hold: an element, `count`, `...` in an array and in
// a call, a list taken apart; and each way the array, or a variable an
// element came from, can change before the read.
function show_all(...$shown_items) { echo count($shown_items), ':'; foreach ($shown_items as $shown_item) { echo is_array_text($shown_item), ','; } echo "\n"; }
function is_array_text($some_value) { return $some_value; }
function add_three($first_number, $second_number, $third_number) { return $first_number * 100 + $second_number * 10 + $third_number; }
$left_number = 3; $right_number = 7;
$number_pair = [$left_number, $right_number];
echo $number_pair[0], $number_pair[1], count($number_pair), "\n";
// the variable an element came from changes
$number_pair = [$left_number, $right_number];
$left_number = 50;
echo $number_pair[0], ' ', $left_number, "\n";
// the array changes
$number_pair = [$left_number, $right_number];
$number_pair[0] = 9;
echo $number_pair[0], count($number_pair), "\n";
$number_pair = [$left_number, $right_number];
$number_pair[] = 4;
echo count($number_pair), $number_pair[2], "\n";
$number_pair = [$left_number, $right_number];
unset($number_pair[0]);
echo count($number_pair), isset($number_pair[0]) ? 'y' : 'n', "\n";
// read and changed in one statement
$number_pair = [$left_number, $right_number];
$sum_number = $number_pair[0] + ($left_number = 1000);
echo $sum_number, "\n";
$number_pair = [$left_number, $right_number];
$sum_number = $number_pair[0] + $left_number++ + $number_pair[0];
echo $sum_number, ' ', $left_number, "\n";
// keys
$name_map = ['size' => $left_number, 'name' => 'box', 'deep' => [$right_number, 'in' => 5]];
echo $name_map['size'], $name_map['name'], $name_map['deep'][0], $name_map['deep']['in'], count($name_map), count($name_map['deep']), "\n";
$number_map = ['1' => $left_number, 'b' => 2];
echo $number_map[1], $number_map['1'], "\n";
$same_map = ['a' => 1, 'a' => $left_number];
echo $same_map['a'], count($same_map), "\n";
// missing keys warn
$number_pair = [$left_number, $right_number];
echo @$number_pair[2], '|', $number_pair[5] ?? 'none', '|', isset($number_pair[1]) ? 'set' : 'not', "\n";
echo $number_pair[2], "\n";
echo $number_pair['x'], "\n";
echo $number_pair[true], $number_pair['1'], $number_pair[1.7], $number_pair[-0], "\n";
// spreads
$first_list = [$left_number, 2];
$second_list = ['x', $right_number];
$joined_list = [...$first_list, 'mid', ...$second_list, ...[8, 9]];
echo count($joined_list), ' ', $joined_list[0], $joined_list[2], $joined_list[4], $joined_list[6], "\n";
$usual_map = ['size' => 1, 'name' => 'usual', 'level' => $left_number];
$given_map = ['name' => $right_number, 'extra' => true];
$whole_map = [...$usual_map, ...$given_map];
foreach ($whole_map as $map_key => $map_value) { echo $map_key, '=', $map_value, ' '; }
echo count($whole_map), $whole_map['name'], "\n";
$mixed_map = [...$usual_map, 'name' => 'own', 'more' => 1];
foreach ($mixed_map as $map_key => $map_value) { echo $map_key, '=', $map_value, ' '; }
echo "\n";
$mixed_list = [...$usual_map, ...$first_list];
foreach ($mixed_list as $map_key => $map_value) { echo $map_key, '=', $map_value, ' '; }
echo "\n";
// calls
$three_list = [$left_number, 2, $right_number];
echo add_three(...$three_list), ' ', add_three(1, ...[2, 3]), ' ', add_three(...[4], ...[5, 6]), "\n";
$two_list = [1, 2];
echo add_three(...$two_list, ...[$left_number]), "\n";
show_all(...$three_list);
show_all(...$three_list, ...$two_list);
// take apart
$point_row = [$left_number, [$right_number, 'name'], 4];
[$one_value, [$two_value, $three_value]] = $point_row;
echo $one_value, $two_value, $three_value, "\n";
[, [, $inner_name]] = $point_row;
echo $inner_name, "\n";
$swap_pair = [$left_number, $right_number];
[$right_number, $left_number] = $swap_pair;
echo $left_number, ' ', $right_number, "\n";
[$left_number, [$right_number, $left_number]] = [$right_number, [$left_number, 5]];
echo $left_number, ' ', $right_number, "\n";
[$first_out, [$second_out]] = [1, [$first_out ?? 'unset']];
echo $first_out, $second_out, "\n";
[$deep_one, [$deep_two, [$deep_three]]] = [1, [2, [3, 4], 5], 6];
echo $deep_one, $deep_two, $deep_three, "\n";
$short_row = [1, [2]];
[$short_one, [$short_two, $short_three]] = $short_row;
echo $short_three ?? "null", "\n";
// in a loop: what the body gave is not what the next turn starts with
$loop_pair = [1, 2];
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    echo $loop_pair[0], count($loop_pair), ' ';
    $loop_pair = [$turn_index, 5, 6];
    echo $loop_pair[0], count($loop_pair), ' ';
}
echo "\n";
$cond_pair = [1, 2];
if ($left_number > 0) { $cond_pair = [7, 8, 9]; }
echo $cond_pair[0], count($cond_pair), "\n";
$cond_pair = [1, 2];
$left_number > 0 && ($cond_pair = [3]);
echo $cond_pair[0], count($cond_pair), "\n";
$cond_pair = [1, 2];
$picked_value = $left_number > 100000 ? $cond_pair[0] : $cond_pair[1];
echo $picked_value, "\n";
$name_text = 'cond_pair';
$cond_pair = [1, 2];
$$name_text = [5];
echo $cond_pair[0], count($cond_pair), "\n";
$cond_pair = [1, 2];
eval('$cond_pair = [6, 6, 6];');
echo $cond_pair[0], count($cond_pair), "\n";
$wide_list = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, $left_number];
echo $wide_list[17], count($wide_list), "\n";
function read_inside($given_number) { $inside_pair = [$given_number, 2]; $given_number = 9; return $inside_pair[0] + count($inside_pair); }
echo read_inside(5), "\n";
// What PHP says of an element that is an array, and the line it names.
function show_three($first_value, $second_value, $third_value) { echo $first_value, $second_value, $third_value, "\n"; return 1; }
$inner_list = [1, 2];
$outer_list = [$inner_list, 'text'];
echo 'x' . $outer_list[0], "\n";
echo "y $outer_list[0] z\n";
echo "y {$outer_list[1]} z\n";
echo $outer_list[0][1], count($outer_list[0]), "\n";
$number_value = 5;
$step_list = [$number_value, 1];
$number_value++;
echo $step_list[0], $number_value, "\n";
$text_value = 'a';
$text_list = [$text_value, 'k' => 1];
$text_value .= 'b';
echo $text_list[0], $text_value, "\n";
$text_list = [$text_value];
echo $text_list[0] . ($text_value = 'z'), $text_value, "\n";
$text_list = [$text_value];
echo $text_list[0], $text_value = 5, $text_list[0], "\n";
$text_list = [$text_value];
$text_value .= $text_list[0];
echo $text_value, "\n";
$text_list = [$text_value, 2];
unset($text_value);
echo $text_list[0], isset($text_value) ? 'set' : 'gone', "\n";
$text_value = 'q';
$text_list = [$text_value, 2];
$text_list[0] .= 'more';
echo $text_list[0], $text_value, "\n";
$count_list = [1, 2];
$count_list[1]++;
echo $count_list[1], "\n";
$walk_list = [$number_value, 3];
foreach ($walk_list as $walk_key => $walk_value) { $walk_list[$walk_key] = $walk_value * 2; }
echo $walk_list[0], $walk_list[1], "\n";
$call_list = [1, 2, 3];
show_three(...$call_list);
$call_list = [$number_value, 2];
echo show_three(...$call_list, ...[7]), "\n";
$bad_list = [$inner_list, 2];
echo $bad_list[1] + 1, "\n";
$key_map = ['a' => $number_value, 'b' => 2];
['b' => $taken_b, 'a' => $taken_a] = $key_map;
echo $taken_a, $taken_b, "\n";
$pair_list = [$number_value, 3];
echo $pair_list[0], count($pair_list), "\n";
$some_list = [1, [2, 3]];
$some_list[1][0] = 9;
echo $some_list[1][0], "\n";
$name_text = 'target_list';
$target_list = [1, 2];
echo ${$name_text}[1], $$name_text[0] ?? 'none', "\n";
$near_list = [$number_value];
$far_value = $near_list[0] + $near_list[0] * count($near_list);
echo $far_value, "\n";
$empty_list = [];
echo count($empty_list), "\n";
$null_list = [null, false, 1.5, 'x'];
echo $null_list[0] ?? 'null', $null_list[1] ? 't' : 'f', $null_list[2], $null_list[3], count($null_list), "\n";
$float_keys = [1.5 => 'a', true => 'b', '5' => 'c'];
echo count($float_keys), $float_keys[1], $float_keys[5], "\n";
echo $bad_list[0] + 1, "\n";
