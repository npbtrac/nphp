<?php
var_dump([], [1, 2, 3], ['a' => 1, 'b' => [true, null]], array(1, 'k' => 2));
var_dump([1.5 => 'float key', true => 'bool key', '07' => 'string key', '7' => 'int key']);
var_dump([...[1, 2], ...['x' => 3, 4], ...[5]], [3 => 'a', 'b', -10 => 'c', 'd']);
$first_value = 'one';
$reference_array = [&$first_value];
$first_value = 'changed';
var_dump($reference_array);
var_dump(count([1, [2, 3]]), count([1, [2, 3]], COUNT_RECURSIVE), count([]));
