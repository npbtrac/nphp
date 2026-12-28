<?php
// `&$GLOBALS['name']` and `&$GLOBALS[$name]`, and what PHP says of a
// global variable with no value.
function f_a() { $k = 'zz'; $r = &$GLOBALS[$k]; $r = 4; $GLOBALS['yy'] = &$r; } f_a(); echo $zz, $yy, "\n"; $zz = 8; echo $yy, "\n";
function f_b() { foreach (['p', 'q', 'r'] as $k) { $GLOBALS[$k] = 1; $h = &$GLOBALS[$k]; $h += 5; unset($h); } }
f_b(); echo $p, $q, $r, "\n"; $arr = $GLOBALS; $p = 100; echo $arr['p'], "\n";
function g_b() { $k = 'p'; $h = &$GLOBALS[$k]; $h = [1, 2]; $h[] = 3; $GLOBALS[$k][] = 4; echo count($h), "\n"; unset($GLOBALS[$k]); echo count($h), isset($GLOBALS['p']) ? 's' : 'u', "\n"; } g_b(); echo isset($p) ? 's' : 'u', "\n";
function h_b(int $p, ...$n) { global ${$n[0]}, ${$n[1]}; $t = ${$n[0]}; ${$n[0]} = ${$n[1]}; ${$n[1]} = $t; return $p; } $one = 1; $two = 2; h_b(3, 'one', 'two'); echo $one, $two, "\n";
$i = 0; $n = 'i'; $ref = &$$n; for ($i = 0; $i < 5; $i++) { if ($ref == 3) { $ref = 10; } } echo $i, $ref, "\n"; $j = 0; $s = 0; while ($j < 100) { $s += $j; $j++; } echo $s, "\n";
static $st = 3; $sn = 'st'; $sr = &$$sn; $sr++; echo $st, "\n"; switch ($$sn) { case 4: echo 'four'; } echo $$sn ? 'y' : 'n', $$sn . 'x', -$$sn, "\n"; $$sn = &$$sn; echo $st, "\n";
$q = 1; $r = &$q; $z = &$c; unset($z); unset($c);
echo $GLOBALS['c']; $k = $GLOBALS['c'] ?? 'n'; echo $k; $GLOBALS['c'] .= 'x'; unset($c); $y = &$c; unset($c); $GLOBALS['c']++;
function f_d() { $k = 'x2'; $v = $GLOBALS[$k]; $w = $GLOBALS['zz']; echo $GLOBALS[$k]; $GLOBALS[$k] .= 'a'; $GLOBALS['q1'] += 1; $GLOBALS['q2']++; $h = $GLOBALS[$k . 'n'][0]; }
f_d(); $k = 'top'; $v = $GLOBALS[$k]; $v = $GLOBALS['top2'];
