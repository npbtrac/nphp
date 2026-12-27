<?php
// `global $$name;`: the script's own variables, named while it runs.
$a = 1; $b = 2;
function f_a($n) { global $$n; $$n++; echo $$n, "\n"; }
f_a('a'); f_a('b'); f_a('new1'); echo $a, $b, $new1, "\n";
function g_a() { $n = 'a'; global $$n; $a = 10; echo $a, "\n"; unset($a); echo isset($a) ? 'set' : 'unset', "\n"; }
g_a(); echo $a, "\n";
function h_a() { global ${'x' . 'y'}, $b; $xy = [1]; $xy[] = $b; }
h_a(); echo count($xy), $xy[1], "\n";
function f_b() { $n = ['a']; global $$n; $Array = 5; echo "x\n"; } f_b(); echo $Array, "\n";
function g_b() { $n = 5; global $$n; ${5} = 'five'; } g_b(); echo ${'5'}, "\n";
function h_b() { global $$undef; ${''} = 'e'; } h_b(); echo ${''}, "\n";
global $x, ${'a'.'b'}, $$z; function k_c() { static $a = 1; $n = 'a'; global $$n; $a++; echo $a; } $a = 10; k_c(); k_c(); echo $a;
function f_d($n) { global $$n; $$n = 'x'; } f_d('GLOBALS2'); echo $GLOBALS2, "\n"; f_d(5); echo ${5}, "\n"; f_d(1.5); echo ${'1.5'}, "\n"; f_d(null); echo ${''}, "\n"; f_d(true); echo ${1}, "\n";
function sw_d() { $n = 'a'; global $$n; $x = &$a; $x = 5; $n = 'b'; global $$n; $b = &$a; $b = 6; } $a = 1; $b = 2; sw_d(); echo $a, $b, "\n";
function many_d() { for ($i = 0; $i < 300; $i++) { $n = "v$i"; global $$n; $$n = $i; } $s = 0; for ($i = 0; $i < 300; $i++) { $n = "v$i"; $s += $$n; } return $s; } echo many_d(), ' ', $v0, $v299, "\n";
[$c, ${'d' . 'd'}] = [1, 2]; $src = [1, [2, 3]]; $k1 = 'k1v'; [&$$k1, [, &${'y' . 'y'}]] = $src; $k1v = 'A'; $yy = 'B'; echo $src[0], $src[1][0], $src[1][1], "\n";
$list = [1, 2]; $nm = 'el'; foreach ($list as $key => &$$nm) { $el = $el * 10 + $key; } echo $list[0], $list[1], "\n"; $o = ['k' => &$$nm, &${'fresh1'}]; $o['k'] = 'w'; echo $el, $list[1], $fresh1 ?? 'null', "\n";
