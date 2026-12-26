<?php
// A call whose own values are references: `func_get_arg`, `func_get_args`,
// types, recursion and values handed on.
function g($x, $y = 2) { $z = &$x; $z = 'new'; $i = rand(0, 0); echo func_get_arg(0), func_get_arg($i), func_num_args(), "\n"; $l = func_get_args(); $z = 'later'; foreach ($l as $v) { echo $v, ','; } echo count($l), "\n"; return $x; }
echo g(1), g(5, 6), "\n";
function s($t) { $u = &$t; $l = func_get_args(); $u .= '!'; $l[0] .= '?'; return $l[0] . $t; }
echo s('a'), "\n";
function a($t) { $u = &$t; $u[] = 9; $l = func_get_args(); $u[] = 10; $l[0][] = 1; return count($l[0]) . count($t) . func_get_arg(0)[1]; }
echo a([1]), "\n";
function n($t) { $u = &$t; $u = null; echo func_get_arg(0) ?? 'null', "\n"; unset($t); $l = func_get_args(); echo count($l), "\n"; }
n(3);
function i(int $t, string $s) { $u = &$t; $u = 'text'; $v = &$s; $v = 5; return $t . $s . ($s === 5 ? 'int' : 'str'); }
echo i(3, 'x'), "\n";
function d($p, $q = [1, 2]) { $r = &$q; $r[] = 3; return count($q) . count($r); }
echo d(1), d(1), "\n";
function b() { for ($i = 0; $i < 3; $i++) { $k = &$m; $m .= $i; unset($k); $k = 'z'; } return $m; }
echo b(), b(), "\n";
function t($t) { $u = &$t; return $t; } $keep = [1]; $got = t($keep); $got[] = 2; echo count($keep), count($got), "\n";
function o($n) { $r = &$n; return $n <= 0 ? 'end' : $n . o($n - 1) . $r; } echo o(4), "\n";
$f = 't'; echo count($f([1, 2, 3])), "\n";
$x = 1; $y = &$x; echo t($y), t(...[$x]), t(t: $y), "\n"; $w = [$x, 'k' => $y, "$x$y"]; $x = 2; echo $w[0], $w['k'], $w[1], "\n";
