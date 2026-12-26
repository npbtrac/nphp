<?php
// Arrays copied while a loop by reference goes over them.
function show_list($label, $list) { echo $label, ':'; foreach ($list as $key => $value) { echo ' ', $key, '=', $value; } echo "\n"; }
$list = [1, 2, 3, 4, 5];
foreach ($list as $key => &$value) { if ($key == 1) { $copy = $list; } $value += 10; }
unset($value); show_list('e', $list); show_list('f', $copy);
function copy_midway() {
$list = [1, 2, 3, 4, 5];
foreach ($list as $key => &$value) { if ($key == 1) { $copy = $list; } $value += 10; if ($key == 3) show_list('mid', $copy); }
unset($value); show_list('e', $list); show_list('f', $copy);
}
copy_midway();
$list = ['a' => 1, 'b' => 2, 'c' => 3, 'd' => 4];
foreach ($list as $key => &$value) { if ($key == 'b') { $copy = $list; } if ($key == 'c') { $copy['new'] = 'n'; } $value .= '!'; }
unset($value); show_list('g', $list); show_list('h', $copy);
$copy['a'] = 'changed'; show_list('i', $list); show_list('j', $copy); $list['b'] = 'z'; show_list('k', $list); show_list('l', $copy);
$list = [1, 2, 3, 4, 5];
foreach ($list as $key => &$value) { if ($key == 1) { $copy = $list; $list[] = 6; } $value += 10; }
unset($value); show_list('m', $list); show_list('n', $copy);
$list = [1, 2, 3, 4, 5]; $holder = [];
foreach ($list as $key => &$value) { $holder[] = $list; $value += 10; if ($key == 2) { $holder[0][3] = 'own'; } }
unset($value); show_list('o', $list); foreach ($holder as $held) { show_list('p', $held); }
$list = [1, 2, 3];
foreach ($list as $key => &$value) { foreach ($list as &$other) { $other++; } unset($other); $copy = $list; foreach ($copy as $one) { echo $one; } $value .= '-'; }
unset($value); echo "\n"; show_list('q', $list); show_list('r', $copy);
$list = [1, 2, 3, 4]; $turns = 0;
foreach ($list as $key => &$value) { if (++$turns == 2) { $copy = $list; $list = [7, 8, 9, 10]; } $value .= 'v'; }
unset($value); show_list('s', $list); show_list('t', $copy);
$list = [1, 2, 3, 4];
$turns = 0; foreach ($list as $key => &$value) { if (++$turns == 2) { $copy = $list; $list = 0; $list = $copy; unset($copy); } $value .= 'v'; }
unset($value); show_list('u', $list);

function copy_given($list) {
foreach ($list as $key => &$value) { if ($key == 1) { $copy = $list; } $value += 10; }
unset($value); show_list('e', $list); show_list('f', $copy);
}
copy_given([1,2,3,4,5]); $n = 3; copy_given([1,2,$n]);
