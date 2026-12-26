<?php
// `$name = &$list[$key]` again and again, in many forms.
function show_list($label, $list) { echo $label, ':'; foreach ($list as $key => $value) { echo ' ', $key, '=', $value; } echo "\n"; }
$l = [1, 2, 3, 4]; $p = &$l[0]; $q = &$l[1]; unset($p, $q);
for ($i = 0; $i < 12; $i++) { $k = $i % 4; $x = &$l[$k]; $x += $i; $x = &$l[$k]; $x++; $copy = $l; $x .= 'a'; $x = (int) $x; show_list('c', $copy); }
show_list('l', $l); unset($x); $copy = $l; foreach ([0, 1, 2, 3, 1, 1] as $k) { $x = &$l[$k]; $x = $k * 10; } show_list('l', $l); show_list('copy', $copy); unset($x);
$m = ['a' => ['b' => 1, 'c' => 2], 'z' => ['b' => 5]]; foreach (['a', 'z', 'a', 'a'] as $k) { $y = &$m[$k]['b']; $y += 100; } unset($y); show_list('m', $m['a']); show_list('m', $m['z']);
$only = 5; $r = &$only; unset($only); $l2 = [1, 2]; $s = &$l2[0]; unset($s); $s = &$l2[0]; $r = &$l2[0]; $r = 9; show_list('l2', $l2); unset($r, $s);
foreach ([0, 5, 1, '1', 'x', 1.7] as $k) { $t = &$l2[$k]; $t .= 'T'; } unset($t); foreach ($l2 as $k => $v) echo $k, '>', $v, ' '; echo "\n";
function take_text(&$list, $k) { $z = &$list[$k]; $z = $z . 'z'; return $z; } echo take_text($l, 1), take_text($l, 1), take_text($l, 9), "\n"; show_list('l', $l);
$str = 'abc'; $arr = ['n' => [[1, 2], [3]]]; for ($i = 0; $i < 4; $i++) { $w = &$arr['n'][$i % 2]; $w[] = $i; } unset($w); show_list('n0', $arr['n'][0]); show_list('n1', $arr['n'][1]);
