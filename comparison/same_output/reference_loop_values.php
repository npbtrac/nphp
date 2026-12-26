<?php
// Loops by reference that compute: numbers, texts, null and floats among the elements, and overflow.
function show_list($label, $list) { echo $label, ':'; foreach ($list as $key => $value) { echo ' ', $key, '='; if ($value === null) echo 'null'; elseif ($value === true) echo 'true'; elseif ($value === false) echo 'false'; else echo $value; } echo "\n"; }
$n = 3; $f = 1.5; $s = '4'; $t = 'x'; $count = 0; $sum = 0;
$a = [1, 2, 3]; foreach ($a as &$v) { $v += $n; } show_list('a', $a); $v = 100; show_list('a2', $a); unset($v);
$a = [1, 2.5, 3]; foreach ($a as &$v) { $v = $v * $f; $count++; } show_list('b', $a); $v = 100; show_list('b2', $a); echo $count, "\n"; unset($v);
$a = [1, '2', 3, null, 5, true, 7]; foreach ($a as &$v) { if ($v == 0) continue; $v += $n; $count++; } show_list('c', $a); $v = 'L'; show_list('c2', $a); echo $count, "\n"; unset($v);
$a = ['2', 1, 3]; foreach ($a as &$v) { $v += 1; } unset($v); show_list('d', $a);
$a = [1, 2, 3]; foreach ($a as &$v) { $v += $s; } unset($v); show_list('e', $a);
$a = ['x' => 1, 'y' => 2, 5 => 3]; unset($a['y']); $a['z'] = 9; foreach ($a as &$v) { $v = 10 - $v; $sum += $v; } unset($v); show_list('add_each', $a); echo $sum, "\n";
$a = [9223372036854775807, 5]; foreach ($a as &$v) { $v++; } unset($v); show_list('count_copy', $a);
$a = [5]; foreach ($a as &$v) { $v--; } $v = 'one'; unset($v); show_list('h', $a);
$a = []; foreach ($a as &$v) { $v++; } show_list('i', $a); unset($v);
$b = 7; $v = &$b; $a = [1, 2]; foreach ($a as &$v) { $v += 1; } echo $b, "\n"; unset($v); show_list('j', $a);
$a = [1, 2, 3, 4]; $c = $a; foreach ($a as &$v) { if ($v < 3) { $v *= 2; } else { $v -= 1; } } unset($v); show_list('k', $a); show_list('k2', $c);
$a = [1, 2, 3, 4]; foreach ($a as &$v) { if ($v == 3) break; $v = 0; } show_list('l', $a); $v = 'B'; show_list('l2', $a); unset($v);
$a = [1, 2, 3]; $r = &$a[1]; foreach ($a as &$v) { $v += 5; } unset($v); echo $r, "\n"; $r = 'R'; show_list('m', $a); unset($r);
$a = [1, 2, 3]; foreach ($a as &$v) { $v += 5; } foreach ($a as &$v) { $v += 1; } foreach ($a as $v) {} show_list('n', $a); unset($v);
function add_each(&$list, $by) { foreach ($list as &$value) { $value += $by; $last = $value; } return $last; } $a = [1, 2]; echo add_each($a, 5), add_each($a, 0.5), "\n"; show_list('o', $a); echo add_each($a, '1'), "\n"; show_list('p', $a);
function count_copy($list) { $total = 0; foreach ($list as &$value) { $value = $value + 1; $total += $value; } $value = 50; return $list; } $a = [1, 2]; show_list('q', count_copy($a)); show_list('r', $a);
$a = [1, 2, 3]; foreach ($a as &$v) { $w = $v; $v = $undefined1 ?? 4; } unset($v); show_list('s', $a);
$a = [1, 2]; foreach ($a as &$v) { $v += $undefined2; } unset($v); show_list('t', $a);
$a = [1, 2]; foreach ($a as &$v) { $new = $v; $v = $new * 2; } echo $new, "\n"; unset($v); show_list('u', $a);
$a = [1, 2, 3]; foreach ($a as &$v) { $v = 7; } unset($v); show_list('v', $a); foreach ($a as &$v) { $v = 1.25; } unset($v); show_list('w', $a);
$a = [3, 4]; foreach ($a as &$v) { $v += $v; } unset($v); show_list('x', $a); foreach ($a as &$v) { $n += $v; $v = $n; } unset($v); show_list('y', $a); echo $n, "\n";
$a = [[1, 2], [3, 4]]; foreach ($a as &$row) { foreach ($row as &$v) { $v += 1; } unset($v); } unset($row); show_list('z', $a[0]); show_list('z', $a[1]);
for ($i = 0; $i < 3; $i++) { $a = [$i, 1]; foreach ($a as &$v) { $v += $i; } } show_list('aa', $a); $v = 0; show_list('ab', $a); unset($v);
$a = [1, 2]; foreach ($a as &$v) { $v++; } $z = $a; $v = 'shared'; show_list('ac', $z); $a[] = 3; show_list('ad', $a); unset($v);
$a = [1, 2, 3]; foreach ($a as &$v) { $a2 = 5; $v += $a2; } unset($v); show_list('ae', $a);
$a = [1, 2, 3]; foreach ($a as &$v) { $a = 4; } unset($v); echo $a, "\n";
$big = 9223372036854775807; $a = [1, 2]; foreach ($a as &$v) { $v += $big; $v -= 0.5; } unset($v); show_list('af', $a);
$a = [1.0, -0.0]; foreach ($a as &$v) { $v = $v * -1; } unset($v); show_list('ag', $a);
