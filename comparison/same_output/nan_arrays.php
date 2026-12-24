<?php
// An array with a NAN in it is identical to itself and to what shares it,
// and to nothing else: a sum is a new array even when nothing was added,
// and two arrays written with the same values are two arrays.
function show_pair($label_text, $left_list, $right_list) {
    echo $label_text, ': ', $left_list === $right_list ? 'same' : 'not same', ', ';
    echo $left_list == $right_list ? 'equal' : 'not equal', ', ', $left_list <=> $right_list, "\n";
}
$nan_list = [1, NAN, 'a' => NAN];
$plain_list = [1, 2.5, 'a' => 'b'];
$other_list = [5, 6];
show_pair('itself', $nan_list, $nan_list);
$copy_list = $nan_list;
show_pair('a copy', $copy_list, $nan_list);
show_pair('a sum that adds nothing', $nan_list + $other_list, $nan_list);
show_pair('a sum with an empty array', $nan_list + [], $nan_list);
show_pair('an empty array plus it', [] + $nan_list, $nan_list);
show_pair('it plus itself', $nan_list + $nan_list, $nan_list);
show_pair('a sum that adds', $nan_list + [7, 8, 9], $nan_list);
show_pair('with no NAN, a sum that adds nothing', $plain_list + $other_list, $plain_list);
show_pair('with no NAN, an empty array plus it', [] + $plain_list, $plain_list);
show_pair('written twice', [NAN], [NAN]);
show_pair('written twice, inside', [[1, NAN]], [[1, NAN]]);
show_pair('written twice with no NAN', [[1, 2.5]], [[1, 2.5]]);
$nested_list = [[NAN], 3];
$nested_copy = $nested_list;
show_pair('a copy of a nested one', $nested_copy, $nested_list);
show_pair('a nested one, a sum that adds nothing', $nested_list + [4], $nested_list);
$nested_copy[1] = 3;
show_pair('a changed copy of a nested one', $nested_copy, $nested_list);

// `+=` on an array something else holds too.
$kept_list = $nan_list;
$kept_list += $other_list;
show_pair('+= that adds nothing', $kept_list, $nan_list);
$kept_list = $nan_list;
$kept_list += [];
show_pair('+= of an empty array', $kept_list, $nan_list);
$kept_list = $nan_list;
$kept_list += $kept_list;
show_pair('+= of itself', $kept_list, $nan_list);
$kept_list = $nan_list;
$kept_list += $nan_list;
show_pair('+= of what it shares', $kept_list, $nan_list);
$kept_list = $plain_list;
$kept_list += $other_list;
show_pair('with no NAN, += that adds nothing', $kept_list, $plain_list);
$kept_list = $nan_list;
$kept_list += [7, 8, 9];
show_pair('+= that adds', $kept_list, $nan_list);
echo count($kept_list), ' ', count($nan_list), "\n";

// The same on an element.
$outer_list = ['in' => $nan_list, 'plain' => $plain_list];
$outer_list['in'] += $other_list;
show_pair('an element, += that adds nothing', $outer_list['in'], $nan_list);
$outer_list['in'] = $nan_list;
$outer_list['in'] += $outer_list['in'];
show_pair('an element, += of itself', $outer_list['in'], $nan_list);
$outer_list['plain'] += $other_list;
show_pair('an element with no NAN', $outer_list['plain'], $plain_list);

// In a loop, where the sum is made many times.
$same_count = 0;
$equal_count = 0;
for ($turn_index = 0; $turn_index < 50; $turn_index++) {
    $turn_list = [$turn_index, $turn_index % 5 == 0 ? NAN : 1.5];
    $sum_list = $turn_list + [0, 0];
    $same_count += $sum_list === $turn_list ? 1 : 0;
    $equal_count += $sum_list == $turn_list ? 1 : 0;
}
echo $same_count, ' ', $equal_count, "\n";
