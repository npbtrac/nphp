<?php
// Code out of any loop and function, which a compiled program writes short:
// sums, steps, joined strings, rand(), values let go of, includes, and what
// their warnings and errors say.
$b = $a + 1; echo $b, "\n";
$c = $a . 'x' . $zz; echo $c, "\n";
$t = 'text'; $t = 5; $t = 'other'; $t = 1.5; echo $t, "\n";
$n = null; $n++; echo $n, "\n"; $s = 'az'; $s++; echo $s, "\n"; $u++; echo $u, "\n"; $k = $s++; echo $k, $s, "\n"; $f = 1.5; $f--; echo $f, "\n";
$m = 9223372036854775807; $m++; echo $m, "\n"; $m = 9223372036854775807 + rand(1, 1); echo $m, "\n";
$x = '5' + '6.5'; echo $x, "\n"; $y = '5 apples' + 2; echo $y, "\n"; $z = true + rand(2, 2); echo $z, "\n";
$q = 10 / rand(4, 4); echo $q, "\n"; $q = 7 % rand(4, 4); echo $q, "\n"; $q = 2 ** rand(3, 3); echo $q, "\n";
mt_srand(42); echo rand(1, 100), ' ', rand(100, 1), ' ', mt_rand(5, 9), "\n"; $r = rand(3, 3000); echo $r, "\n";
echo include 'once_run_sum.inc', "\n"; echo include_once 'once_run_text.inc', "\n"; echo include_once 'once_run_text.inc', "\n"; echo include 'once_run_count.inc', "\n";
$g = include 'once_run_count.inc'; echo $g, "\n";
$list = [1, 2]; $list = 'text' . rand(1, 1); echo $list, "\n"; $list = [3]; $list = 7; echo $list, "\n";
function deep($v) { $w = $v + $nothing; return $w . $none; } echo deep(4), "\n";
$name = 'li' . 'st'; echo $$name + 1, "\n"; $$name = 'by name'; echo $list, "\n";
eval('$list = $list . " eval"; $undefined_there + 1;'); echo $list, "\n";
$bad = [] + rand(1, 1);
