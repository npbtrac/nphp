<?php
// `&$$name`, `$$name = &$other` and `&$$name` in an array or a `foreach`.
$x = 5; $n = 'y'; $$n = &$x; $y = 7; echo $x, "\n";
$m = 'x'; $z = &$$m; $z .= 'q'; echo $x, $y, $z, "\n";
$k = 'fresh'; $w = &$$k; echo isset($fresh) ? 1 : 0; $w = 3; echo $fresh, "\n";
$list = [&$$m, 2]; $list[0] = 'in'; echo $x, "\n";
foreach ([1, 2] as $$n) {} echo $x, "\n";
$arr = [1, 2, 3]; $an = 'arr'; foreach ($$an as &$v) { $v *= 2; } unset($v); echo $arr[0] . $arr[1] . $arr[2], "\n";
$l = [1, 2, 3]; $n = 'q'; foreach ($l as &$$n) { $$n *= 2; } $q = 100; echo $l[0] . $l[1] . $l[2], "\n"; [$z, &$$n] = $l; $q = 9; echo $l[0] . $l[1] . $l[2], "\n";
$fn = function () use (&$q) { $q++; }; $fn(); echo $$n, "\n"; $m = 'q2'; $$m = &$l[0]; $$m = 'first'; echo $l[0], "\n"; ${'c' . 'd'} = &$$m; $cd = 's'; echo $l[0], $q2, "\n"; unset($$m); $cd = 't'; echo $l[0], isset($q2) ? 1 : 0, "\n";
$u = 'none'; foreach ($$u as &$v) { echo 'x'; } echo isset($none) ? 's' : 'u', "\n";
$l = ['a' => 1, 'b' => 2]; $n = 'l'; foreach ($$n as $k => &$v2) { $v2 .= $k; } unset($v2); echo $l['a'], $l['b'], "\n";
$x = &$$n['c']['d']; $x = 'deep'; echo $l['c']['d'], "\n"; $$n['e'] = &$x; $x = 'both'; echo $l['c']['d'], $l['e'], "\n";
$copy = $l; $x = 'after'; echo $copy['e'], $l['e'], "\n";
function add_c(&$p) { $p .= '+'; return $p; }
$fn = 'add_c'; $m = 'word'; $word = 'w'; $fn($$m); echo $word, "\n"; echo $fn(${'wo' . 'rd'}), $word, "\n"; add_c($$n['a']); echo $l['a'], "\n"; $fn($$n['b']); echo $l['b'], "\n"; add_c($$n['new']); echo $l['new'], "\n";
$w2 = 'made'; add_c($$w2); echo $made, "\n"; $fn(p: $$w2); echo $made, "\n"; add_c(p: $$w2); echo $made, "\n";
function f_d($n) { $r = &$$n; $r = 3; extract(['e1' => 4]); $m = 'e1'; $s = &$$m; $s++; echo $e1, ' '; foreach (compact('e1', 'm', 'r') as $v) echo ' ', $v; foreach (get_defined_vars() as $v) echo ' ', $v; echo "\n"; unset($$n); $r = 9; echo $$n ?? 'gone', "\n"; }
f_d('dyn'); f_d('n'); f_d('r');
function g_d() { for ($i = 0; $i < 2000; $i++) { $n = 'v' . $i; $$n = &$last; $last = $i; } echo $v0, $v1999, $last, "\n"; } g_d();
function rec_d($d) { $n = 'loc'; $x = &$$n; $x = $d; if ($d) rec_d($d - 1); echo $loc ?? 'u', $x; } rec_d(5); echo "\n";
function arr_d() { $n = 'a'; $a = [1, 2]; $c = $a; $x = &$$n[0]; $x = 7; echo $a[0], $c[0], "\n"; $$n = &$$n[1]; echo $a, "\n"; $k = 'q'; $$k['x']['y'] = &$a; $a = 'deep'; echo $q['x']['y'], "\n"; } arr_d();
$names = ['p' => 1, 'q' => 2]; foreach ($names as $key => $val) { global $$key; $$key = $val; } echo $p + $q, "\n";
