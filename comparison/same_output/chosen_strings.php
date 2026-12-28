<?php
// `condition ? 'one' : 'other'` of every kind of condition, and numbers
// changed in the references that hold them.
$list = [0, 1, '', '0', 'a', 0.0, 1.5, null, true, false, [], [1], -0.0, "0.0"];
foreach ($list as $value) { $a = $value ? 'one' : 'other'; $b = !$value ? 'one' : 'other'; echo $a, $b, ' '; }
for ($i = 0; $i < 6; $i++) { $c = $i % 2 ? "odd$i" : 'even'; $c = $i > 3 ? 'big' : 'small'; $d = $i ? 'x' : 'y'; $e = $c . $d; echo $e; $e = rand(0, 0) ? 'p' : 'q'; echo $e; $e = $i & 1 ? 'x' : 5; echo $e; }
function pick_a($v) { return $v ? 'yes' : 'no'; }
function named_a($v) { $r = $v ?: 'none'; $s = isset($v) ? 'set' : 'unset'; $s .= $v ? 'A' : 'B'; return "$r$s"; }
foreach ([0, 1, 'k'] as $v) { echo pick_a($v), named_a($v), "\n"; }
$r = &$shown; $shown = $list ? 'full' : 'empty'; echo $r; $shown = $missing ? 'full' : 'empty'; echo $r, $shown;
$i = 0; while ($i < 4) { $t = $i++ % 2 ? 'left' : 'right'; if ($t == 'left' ? 'l' : '') echo $t; $u = &$$t; $u = $t; $u = $i; unset($u); } echo $left, $right;
$x = 9223372036854775800; $r = &$x; $y = 5; $z = &$y; $s = '7'; $q = &$s; $f = 1.5; $g = &$f; $u = null; $w = &$u; $c = 3;
for ($i = 0; $i < 4; $i++) {
  $r += $c; $z -= $c; $z *= -7; $q += $c; $g += $c; $w += $c; $z++; $r--; $w--; $g++; $q *= $s; $z += $z; $r += 4;
  echo $x, ' ', $y, ' ', $s, ' ', $f, ' ', $u, "\n"; $c = $i == 1 ? 1.5 : ($i == 2 ? '4' : $c);
}
function f_b(&$p, $n) { $p -= $n; $p *= 3; $p++; return $p; }
$l = [1, 2]; $k = 'l'; $m = -9223372036854775807; echo f_b($$k[0], 4), f_b($m, 1), f_b($m, 1), $l[0], $m, "\n";
$m = PHP_INT_MIN; $o = &$m; $o--; echo $m, "\n"; $m = 4611686018427387904; $o *= 2; echo $m, "\n"; $o += $undefined; echo $m;
