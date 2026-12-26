<?php
// Loops by reference whose reference something keeps, or whose array changes on the way.
function show_list($label, $list) { echo $label, ':'; foreach ($list as $key => $value) { echo ' ', $key, '=', $value; } echo "\n"; }
$list = [1, 2, 3, 4, 5];
foreach ($list as &$value) { $value *= 2; }
show_list('a', $list); $value = 99; show_list('b', $list); unset($value); show_list('c', $list);
$list = [1, 2, 3, 4, 5]; $kept = null;
foreach ($list as $key => &$value) { if ($key == 1) { $kept = &$value; } $value += 10; }
$kept = 'k'; show_list('d', $list); unset($value, $kept);
$list = [1, 2, 3, 4, 5];
foreach ($list as $key => &$value) { if ($key == 1) { $copy = $list; } $value += 10; }
unset($value); show_list('e', $list); show_list('f', $copy);
$list = [1, 2, 3, 4, 5];
foreach ($list as $key => &$value) { if ($key < 3) { $list[] = $value * 100; } $value++; }
unset($value); show_list('g', $list);
$list = [1, 2, 3, 4, 5];
foreach ($list as $key => &$value) { if ($key == 1) { unset($list[1], $list[2]); } $value++; }
unset($value); show_list('h', $list);
$list = [1, 2, 3, 4, 5];
foreach ($list as $key => &$value) { if ($key == 1) { unset($value); $value = 7; } if ($key == 3) { $value = 8; } }
unset($value); show_list('i', $list);
$list = [1, 2, 3, 4, 5]; $other = 'o';
foreach ($list as $key => &$value) { if ($key == 1) { $value = &$other; } $value .= 'x'; }
unset($value); show_list('j', $list); echo $other, "\n";
$list = ['a' => 'x', 'b' => 'y', 3 => 'z'];
foreach ($list as $key => &$value) { $value .= $key; if ($key === 'b') { $list = ['q' => 1, 'r' => 2, 's' => 3]; } }
unset($value); show_list('k', $list);
$list = [1, 2, 3];
foreach ($list as $key => &$value) { if ($key == 1) { $list = 'text'; } echo $value, ' '; }
echo $list, "\n"; unset($value);
$list = [[1, 2], [3, 4], [5, 6]];
foreach ($list as &$inner) { foreach ($inner as &$value) { $value *= 3; } unset($value); $inner[] = 0; }
unset($inner); foreach ($list as $inner) { show_list('l', $inner); }
$list = [3, 1, 2];
foreach ($list as &$first) { foreach ($list as &$second) { if ($second > $first) { $temp = $first; $first = $second; $second = $temp; } } }
unset($first, $second); show_list('m', $list);
$list = [1, 2, 3]; $value = 5;
foreach ($list as &$value) { } foreach ($list as $value) { } show_list('n', $list); unset($value);
foreach ($missing as &$value) { echo 'never'; } unset($value);
$number = 5; foreach ($number as &$value) { echo 'never'; } unset($value); echo $number, "\n";
$list = []; foreach ($list as &$value) { } $value = 4; echo count($list), $value, "\n"; unset($value);
function change_each($list, $limit) { foreach ($list as $key => &$value) { if ($key == $limit) { return $list; } $value = "<$value>"; } return $list; }
show_list('o', change_each(['p', 'q', 'r'], 1)); show_list('p', change_each(['p', 'q', 'r'], 9));
function drop_all() { $list = [1, 2, 3]; foreach ($list as $key => &$value) { $value++; echo $value; if ($key == 1) { unset($list); } } echo isset($list) ? 'set' : 'gone', "\n"; }
drop_all();
foreach ([1, 2, 3] as &$value) { $value++; echo $value; } unset($value); echo "\n";
$list = [1, 2, 3, 4]; $taken = [];
foreach ($list as &$value) { $taken[] = &$value; $value *= 2; } unset($value);
foreach ($taken as &$value) { $value++; } unset($value); show_list('q', $list);
$list = [1, 2, 3];
foreach ($list as $list) { echo $list; } echo "\n";
$list = [1, 2, 3]; foreach ($list as $key => &$list) { echo $key; } echo "\n"; unset($list);
$list = [1, 2, 3]; foreach ($list as $value => &$value) { echo $value; } echo "\n"; unset($value);
