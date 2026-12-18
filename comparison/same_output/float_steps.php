<?php
// Floats, whole numbers and written floats in arithmetic, ++ and --,
// division of numbers below zero.
$total = '';
for ($i = -20; $i < 21; $i++) {
    $a = $i / 8;
    $b = $i / 3;
    $c = $i / 1;
    $d = -$i / 16;
    $x = $a + 0.25; $y = $a * 2.0; $z = 1.5 - $a; $w = 2.5 / ($a + 100); $v = 0.5 * $i; $u = $i - 0.125; $t = 7.0 / 2;
    $s = $a; $s++; $s--; $s--;
    $big = 9223372036854775807 + $i; $big2 = 1e18 * $i;
    $m = $a + '1.5'; $q = ' 2.5' + $a; $r = $a . '';
    $e = $i; $e++; $e--;
    echo $a, ' ', $b, ' ', $c, ' ', $d, ' ', $x, ' ', $y, ' ', $z, ' ', $w, ' ', $v, ' ', $u, ' ', $t, ' ', $s, ' ', $big, ' ', $big2, ' ', $m, ' ', $q, ' ', $r, ' ', $e, "\n";
    echo $tv = $i / 4, ' ', ($tv === $tv + 0.0 ? 'f' : 'i'), "\n"; echo $tv = $a * 0.0, ' ', ($tv === $tv + 0.0 ? 'f' : 'i'), "\n"; echo $tv = -0.0 * $a, ' ', ($tv === $tv + 0.0 ? 'f' : 'i'), "\n";
}
$f = 0.1; $f++; echo $f, "\n"; $g = -0.5; $g++; echo $tv = $g, ' ', ($tv === $tv + 0.0 ? 'f' : 'i'), "\n"; $h = 1e308; echo $tv = $h * 10.0, ' ', ($tv === $tv + 0.0 ? 'f' : 'i'), "\n"; echo $tv = -$h * 10.0, ' ', ($tv === $tv + 0.0 ? 'f' : 'i'), "\n";
$k = -9223372036854775807 - 1; echo $tv = $k / 2, ' ', ($tv === $tv + 0.0 ? 'f' : 'i'), "\n"; echo $tv = $k / 3, ' ', ($tv === $tv + 0.0 ? 'f' : 'i'), "\n"; echo $tv = (-$k) / 2, ' ', ($tv === $tv + 0.0 ? 'f' : 'i'), "\n";
$n = 1.5; echo $tv = $n % 1, ' ', ($tv === $tv + 0.0 ? 'f' : 'i'), "\n";
