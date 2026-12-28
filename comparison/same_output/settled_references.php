<?php
// An element only its own array has a reference of is a value like any
// other in a copy of the array, whatever took the reference before.
function bump_a(&$p) { $p++; return $p; }
function f1_a() { $list = [1, 2]; bump_a($list[0]); $copy = $list; $list[0] = 'z'; echo $copy[0], $list[0], "\n"; }
function f2_a() { $list = [1, 2]; bump_a($list[0]); $copy = $list; $copy[0] = 'z'; echo $copy[0], $list[0], "\n"; }
function f3_a() { $list = [1, 2]; $r = &$list[0]; unset($r); $copy = $list; $list[0] = 'z'; echo $copy[0], $list[0], "\n"; }
function f4_a() { $list = [1, 2]; bump_a($list[0]); $copy = $list; $list[] = 'z'; $list[0] = 5; echo $copy[0], $list[0], "\n"; }
function f5_a() { $list = ['a' => 1, 'b' => 2]; bump_a($list['a']); $copy = $list; $list['a'] = 'z'; echo $copy['a'], $list['a'], "\n"; }
function f6_a() { $list = [1, 2]; bump_a($list[0]); $copy = $list; $i = 0; $list[$i] .= 'z'; echo $copy[0], $list[0], "\n"; }
function f7_a() { $list = [1, 2]; bump_a($list[0]); $copy = $list; $list[0]++; echo $copy[0], $list[0], "\n"; }
function f8_a($list) { bump_a($list[0]); $copy = $list; $list[0] = 'z'; echo $copy[0], $list[0], "\n"; }
function f9_a() { $list = [1, 2]; bump_a($list[0]); for ($i = 0; $i < 3; $i++) { $copy = $list; $list[0] = $i; echo $copy[0], $list[0], ' '; } echo "\n"; }
f1_a(); f2_a(); f3_a(); f4_a(); f5_a(); f6_a(); f7_a(); f8_a([1, 2]); f9_a();
function bump_b(&$p) { $p = (int) $p + 1; return $p; }
function plain_b($p) { return $p; }
function f1_b($fn) { $list = [1, 2]; $fn($list[0]); $copy = $list; $list[0] = 'z'; echo $copy[0], "\n"; }
function f2_b($fn) { $list = [1, 2]; $a = 1; $r = $fn($list[0]); $copy = $list; $list[0] = 'z'; echo $copy[0], $r, "\n"; }
function f3_b($fn) { $list = [1, 2]; for ($i = 0; $i < 2; $i++) { $fn($list[$i]); } $copy = $list; $list[0] = 'z'; $list[1] = 'q'; echo $copy[0], $copy[1], "\n"; }
f1_b('bump_b'); f1_b('plain_b'); f2_b('bump_b'); f2_b('plain_b'); f3_b('bump_b');
$fn = 'bump_b'; $list = [1, 2]; $fn($list[0]); $copy = $list; $list[0] = 'z'; echo $copy[0], "\n";
function bump_c(&$p, $q = 0) { $p = (int) $p + 1 + $q; return $p; }
function f1_c($fn) { $list = [1, 2]; $fn(p: $list[0]); $copy = $list; $list[0] = 'z'; echo $copy[0], "\n"; }
function f2_c($fn) { $list = [1, 2]; $fn(q: 4, p: $list[0]); $copy = $list; $list[0] = 'z'; echo $copy[0], "\n"; }
function f3_c() { $list = [1, 2]; bump_c(...$list); $copy = $list; $list[0] = 'z'; echo $copy[0], "\n"; }
function f4_c($fn) { $list = [1, 2]; $fn(...$list); $copy = $list; $list[0] = 'z'; echo $copy[0], "\n"; }
function f5_c($fn) { $list = [1, 2]; $fn($list[0], ...[3]); $copy = $list; $list[0] = 'z'; echo $copy[0], "\n"; }
function f6_c() { $list = [1, 2]; [&$a, $b] = $list; unset($a); $copy = $list; $list[0] = 'z'; echo $copy[0], "\n"; }
function f7_c() { $list = [1, 2]; foreach ($list as &$v) { $v++; } unset($v); $copy = $list; $list[1] = 'z'; echo $copy[1], "\n"; }
function f8_c() { $list = [1, 2]; $o = [&$list[0]]; unset($o); $copy = $list; $list[0] = 'z'; echo $copy[0], "\n"; }
function f9_c() { $list = [1, 2]; $c = function () use (&$list) { $list[] = 1; }; $c(); $m = [&$list]; unset($c); unset($m); $all = ['l' => $list]; $list[0] = 'q'; echo $all['l'][0], count($list), "\n"; }
function g1_c() { $m = [1, 2]; $list = [&$m]; unset($m); $copy = $list; $list[0][] = 'z'; echo count($copy[0]), "\n"; }
function &el_c(&$l) { return $l[0]; } function g2_c() { $list = [1, 2]; $r = &el_c($list); $r = 7; unset($r); $copy = $list; $list[0] = 'z'; echo $copy[0], "\n"; }
function g3_c() { $list = [1, 2]; $x = el_c($list); $copy = $list; $list[0] = 'z'; echo $copy[0], $x, "\n"; } function g4_c() { $list = [1, 2]; $o = []; $o['a'] = &$list[0]; unset($o['a']); $copy = $list; $list[0] = 'z'; echo $copy[0], "\n"; }
f1_c('bump_c'); f2_c('bump_c'); f3_c(); f4_c('bump_c'); f5_c('bump_c'); f6_c(); f7_c(); f8_c(); f9_c(); g1_c(); g2_c(); g3_c(); g4_c();
