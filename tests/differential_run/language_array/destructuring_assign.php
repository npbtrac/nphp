<?php
[$first_value, [$second_value, $third_value]] = [1, [2, 3]];
['x' => $x_value, 'y' => $y_value] = ['x' => 7];
var_dump($first_value, $second_value, $third_value, $x_value, $y_value);
[, $skipped_value] = ['a', 'b'];
list($list_value) = ['from list'];
var_dump($skipped_value, $list_value);
$left_value = 'L';
$right_value = 'R';
[$left_value, $right_value] = [$right_value, $left_value];
var_dump($left_value, $right_value);
[$int_first, $int_second] = 5;
[$null_first] = null;
var_dump($int_first, $null_first);
$target_array = [];
[$target_array['a'], $target_array['b']] = [1, 2];
var_dump($target_array, [$result_value] = ['whole']);
