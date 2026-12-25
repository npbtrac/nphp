<?php
// Small functions that read `...$rest` or `func_get_args()` by numbers
// and count them, which nphp runs with no list made; and those that do
// more with the list.
function add_rest($start_number, ...$rest_items) { return $start_number + $rest_items[0] + $rest_items[1] + count($rest_items); }
function count_given($first_value) { $given_items = func_get_args(); return $given_items[1] + count($given_items); }
function count_rest(...$rest_items) { return count($rest_items); }
function join_rest($glue_text, ...$rest_items) { return $rest_items[0] . $glue_text . $rest_items[2]; }
function give_rest(...$rest_items) { return $rest_items; }
function change_first($first_value, $second_value) { $first_value = 9; $given_items = func_get_args(); return $given_items[0] + count($given_items); }
function read_default($first_value, $second_value = 5) { $given_items = func_get_args(); return count($given_items) . ':' . $given_items[0]; }
function loop_rest(...$rest_items) { $sum_number = 0; foreach ($rest_items as $rest_item) { $sum_number += $rest_item; } return $sum_number; }
function key_rest(...$rest_items) { $key_number = 1; return $rest_items[$key_number]; }
function isset_rest(...$rest_items) { return isset($rest_items[1]) ? 'two' : 'fewer'; }
function write_rest(...$rest_items) { $rest_items[0] = 5; return $rest_items[0] + count($rest_items); }
$first_number = 10; $second_number = 20;
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    echo add_rest($first_number, $second_number, 3), ' ', add_rest($turn_index, 1, 2, 3, 4), ' ';
    echo count_given($first_number, $second_number), ' ', count_given(1, $turn_index, 3), ' ';
    echo count_rest(), count_rest(1), count_rest($turn_index, 2), ' ';
    echo join_rest('-', 'a', 'b', 'c' . $turn_index), ' ', count(give_rest(1, 2, 3)), ' ';
    echo change_first(1, 2), ' ', read_default(7), ' ', read_default(7, 8), ' ', loop_rest(1, 2, $turn_index), ' ';
    echo key_rest(4, 5), isset_rest(1), isset_rest(1, 2), write_rest(1, 2, 3), "\n";
}
echo add_rest($first_number, $first_number = 100, $first_number + 1), ' ', $first_number, "\n";
echo add_rest(...[1, 2, 3]), ' ', add_rest(1, ...[2, 3]), "\n";
$known_list = [1, 2, 3];
echo add_rest(...$known_list), count_rest(...$known_list), "\n";
echo add_rest(1, 2), "\n";
echo count_given(1), "\n";
echo add_rest(1), "\n";
