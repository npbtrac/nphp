<?php
// Arrays compared and joined with +, and copies that stay apart.
function show_flag($shown_value) { return $shown_value === true ? 'T' : ($shown_value === false ? 'F' : $shown_value); }
function compare_both($left_value, $right_value) {
    echo show_flag($left_value == $right_value), show_flag($left_value === $right_value),
        show_flag($left_value != $right_value), show_flag($left_value !== $right_value),
        show_flag($left_value <> $right_value), show_flag($left_value < $right_value),
        show_flag($left_value > $right_value), show_flag($left_value <= $right_value),
        show_flag($left_value >= $right_value), ' ', $left_value <=> $right_value, "\n";
}
compare_both([], []);
compare_both([1, 2], [1, 2]);
compare_both([1, 2], ['1', 2.0]);
compare_both([1, 2], [1 => 2, 0 => 1]);
compare_both(['a' => 1, 'b' => 2], ['b' => 2, 'a' => 1]);
compare_both([1, 2, 3], [9, 9]);
compare_both([1, 2], [1, 3]);
compare_both(['a' => 1], ['b' => 1]);
compare_both(['b' => 1], ['a' => 1]);
compare_both([0], [null]);
compare_both([[1, [2, 'x']]], [[1, [2, 'x']]]);
compare_both([[1, [2, 'x']]], [[1, [2, 'y']]]);
compare_both(['1e1'], ['10']);
compare_both(['abc'], [0]);
compare_both([], null);
compare_both([], false);
compare_both([1], true);
compare_both([], 0);
compare_both([1], 'Array');
compare_both(5, [1, 2]);
compare_both([1.0], [1]);
compare_both([-0.0], [0.0]);

$left_items = ['a' => 1, 'b' => 2, 5 => 'five'];
$right_items = ['b' => 'other', 'c' => 3, 5 => 'no', 6 => 'six'];
$joined_items = $left_items + $right_items;
echo count($joined_items), $joined_items['a'], $joined_items['b'], $joined_items['c'], $joined_items[5], $joined_items[6], "\n";
$joined_items[] = 'next';
echo $joined_items[7], ' ', count($left_items), count($right_items), "\n";
$left_items += $right_items;
echo $left_items === ['a' => 1, 'b' => 2, 5 => 'five', 'c' => 3, 6 => 'six'] ? 'same' : 'different', "\n";
echo ([1, 2, 3] + [7, 8, 9, 10])[3], count([] + [1]), count([1] + []), "\n";

// Copies stay apart: assigned, given, given back, in arrays, by name.
function change_given($given_items) { $given_items['new'] = 1; $given_items['in'][] = 2; return $given_items; }
$first_items = ['in' => [1]];
$second_items = $first_items;
$second_items['in'][] = 5;
$third_items = change_given($first_items);
$list_name = 'fourth_items';
$$list_name = $third_items;
$$list_name['in'] = [];
$fifth_items = [$first_items, $first_items];
$fifth_items[0]['in'][0] = 'changed';
eval('$sixth_items = $fifth_items; $sixth_items[1]["in"] = "eval";');
echo count($first_items['in']), count($second_items['in']), count($third_items['in']), count($fourth_items['in']), "\n";
echo $first_items['in'][0], $fifth_items[0]['in'][0], $fifth_items[1]['in'][0], $sixth_items[1]['in'], "\n";
$first_items['self'] = $first_items;
$first_items['self']['self'] = $first_items;
echo count($first_items), count($first_items['self']), count($first_items['self']['self']['self']), "\n";
$swap_first = [1];
$swap_second = [2, 2];
$swap_kept = $swap_first;
$swap_first = $swap_second;
$swap_second = $swap_kept;
$swap_first[] = 3;
echo count($swap_first), count($swap_second), count($swap_kept), "\n";
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $turn_list = [1, 2, 3];
    $turn_list[$turn_index] = 'x';
    echo $turn_list[0], $turn_list[1], $turn_list[2], ' ';
}
echo "\n";
