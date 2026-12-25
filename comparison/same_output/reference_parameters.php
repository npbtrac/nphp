<?php
function add_total(&$total, $number) { $total += $number; }
function set_new(&$given) { $given = 'made'; }
function grow_list(array &$list, $item = 4) { $list[] = $item; return count($list); }
function chain_call(&$value) { add_total($value, 10); }
function drop_name(&$value) { unset($value); $value = 'local'; }
function swap_values(&$left, &$right) { $kept = $left; $left = $right; $right = $kept; }
function &find_place(array &$table, $key) { return $table[$key]; }
function same_twice(&$left, &$right) { $left++; $right++; return $left; }
function rest_all(&...$rest) { foreach ($rest as $key => $item) { $rest[$key] = $item * 2; } }
$sum = 1; add_total($sum, 2); chain_call($sum); echo $sum, "\n";
set_new($fresh); echo $fresh, "\n";
set_new($table['x']['y']); echo $table['x']['y'], "\n";
set_new($items[]); echo count($items), $items[0], "\n";
$list = [1, 2]; $kept = $list; echo grow_list($list), count($kept), "\n";
drop_name($sum); echo $sum, "\n";
swap_values($sum, $fresh); echo $sum, $fresh, "\n";
$cells = ['p' => 1]; $cell = &find_place($cells, 'p'); $cell = 50; echo $cells['p'], "\n";
$cell_copy = find_place($cells, 'p'); $cell_copy = 1; echo $cells['p'], "\n";
$number = 1; echo same_twice($number, $number), $number, "\n";
$x = 2; $y = 3; rest_all($x, $y); echo $x, $y, "\n";
$name = 'add_total'; $name($x, 5); echo $x, "\n";
add_total(number: 5, total: $x); echo $x, "\n";
$values = [1, 2]; $values[0] = &$x; add_total(...$values); echo $x, "\n";
function give_number() { return 5; }
add_total(give_number(), 1);
echo call_user_func('add_total', $x, 1), $x, "\n";
call_user_func_array('add_total', [&$x, 1]); echo $x, "\n";
