<?php
// Loops by reference over whole numbers, with counters, and sums of variables that share a value.
function show_list($label, $list) { echo $label, ':'; foreach ($list as $key => $value) { echo ' ', $key, '=', $value; } echo "\n"; }
$a = []; for ($i = 0; $i < 20; $i++) $a[] = $i; $c = 0; $m = 3; $t = 'old';
foreach ($a as &$v) { $c++; $t = $v; $v = $v * $m + $c; $v -= 2; } unset($v); show_list('a', $a); echo $c, ' ', $t, "\n";
$a = [1, 2, 9223372036854775807, 4, 5, 6]; $c = 0; foreach ($a as &$v) { $c += 2; $v += 1; $last = $c; } unset($v); show_list('b', $a); echo $c, ' ', $last, "\n";
$a = [1, 2, 3, 4.5, 5, 6]; $c = 10; foreach ($a as &$v) { $c--; $v *= $c; } $v = 0; show_list('c', $a); echo $c, "\n"; unset($v);
$a = [1, 2, 3, 'x' => 4, 5, 6]; unset($a[1]); $c = 9223372036854775804; foreach ($a as &$v) { $c++; $v = $c; } unset($v); show_list('d', $a); echo $c, "\n";
$a = [5, 6, 7, 8]; $b = &$a[2]; $c = 0; foreach ($a as &$v) { $c += $v; $v = $c; } unset($v); echo $b, "\n"; show_list('e', $a); $b = 0; show_list('e', $a); unset($b);
$a = [1, 2, 3]; $a2 = $a; foreach ($a as &$v) { $v += $v; $v += $v; } show_list('f', $a); show_list('f', $a2); $v = 'end'; show_list('f', $a);
unset($v); $x = 5; $y = 2.5; $z = &$x; $w = &$y; $n = 0; for ($i = 0; $i < 3; $i++) { $n += $z + $w; $w = $i; $n = $n - ($z * $w); $z = 9223372036854775807; } echo $n, ' ', $z, ' ', $w, "\n";
$s1 = 1; $s2 = 2; $r1 = &$s1; $r2 = &$s2; for ($i = 0; $i < 4; $i++) { $q = ($i % 2 ? $r1 : $r2) + $r2; $r1 += $q; echo $q, ' ', $r1 - $r2, "\n"; }
$list = [10, 20, 30]; $h = &$list[1]; for ($i = 0; $i < 6; $i++) { $h = &$list[$i % 3]; $h += $i; $k = &$list[2]; $k--; $j = 'x' . $h . $k; } echo $j; show_list('g', $list); unset($h, $k); $keep = $list; $h = &$list[0]; $h = 'only'; show_list('g', $keep); show_list('g', $list);
function &pick_item(&$some, $at) { return $some[$at]; } for ($i = 0; $i < 5; $i++) { $p = &pick_item($list, $i % 4); $p .= $i; $p = &pick_item($list, 2 - $i % 2); $p .= '-'; } unset($p, $h); show_list('h', $list);
