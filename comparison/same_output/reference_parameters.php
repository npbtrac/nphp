<?php
// Parameters by reference (`&$name`), called by the names of their functions.
function add_total(&$total, $number) { $total += $number; }
function set_new(&$given) { $given = 'made'; }
function grow_list(&$list, $item = 4) { $list[] = $item; return count($list); }
function chain_call(&$value) { add_total($value, 10); }
function drop_name(&$value) { unset($value); $value = 'local'; }
function swap_values(&$left, &$right) { $kept = $left; $left = $right; $right = $kept; }
function same_twice(&$left, &$right) { $left++; $right++; return $left; }
function unused(&$never) { return 7; }
function fallback(&$given = 5, $plus = 1) { $given += $plus; return $given; }
$sum = 1; add_total($sum, 2); chain_call($sum); echo $sum, "\n";
set_new($fresh); echo $fresh, "\n";
$list = [1, 2]; $kept = $list; echo grow_list($list), count($kept), count($list), "\n";
for ($i = 0; $i < 200; $i++) { grow_list($list, $i); } echo count($list), $list[100], "\n";
drop_name($sum); echo $sum, "\n";
swap_values($sum, $fresh); echo $sum, $fresh, "\n";
$number = 1; echo same_twice($number, $number), $number, "\n";
echo unused($nothing), $nothing === null ? 'null' : 'set', unused($number), "\n";
echo fallback(), fallback(), fallback($number), fallback($number, 5), $number, "\n";
function inner($start) { $kept = $start; add_total($kept, 1); add_total($start, 5); return $kept . ',' . $start; }
echo inner(3), inner(4.5), "\n";
function deep(&$count, $left) { if ($left > 0) { $count++; deep($count, $left - 1); $count .= '.'; } }
$count = 0; deep($count, 5); echo $count, "\n";
function order(&$first, $second, $third) { return $first . $second . $third; }
$n = 1; echo order($n, $n = 2, $n), $n, "\n";
function late(&$cell) { static_free($cell); return $cell; } function static_free(&$cell) { $cell = [$cell, $cell]; }
$v = 'x'; $w = $v; late($v); late($v); echo count($v), count($v[0]), $w, "\n";
if (rand(1, 1)) { function maybe(&$cell) { $cell = 'maybe'; } }
$m = 1; maybe($m); echo $m, "\n";
$total = 0; for ($i = 0; $i < 1000; $i++) { add_total($total, $i); } echo $total, "\n";
function loop(&$sum) { for ($i = 0; $i < 10; $i++) { $sum += $i; } foreach ([1, 2] as $sum) { } } $s = 0; loop($s); echo $s, "\n";
$ref = &$total; set_new($ref); echo $total, "\n"; echo count($list), strcase($list), "\n"; function strcase(&$l) { $l = 1; return $l; }
