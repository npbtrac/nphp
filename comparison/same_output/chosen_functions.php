<?php
// Calls of functions with several bodies, of which the run declares one,
// in loops, by other spellings, with names and default values, before and
// after the loop that calls them has started (epic 19): nphp must print
// exactly what PHP 8.5.13 prints, in both modes.
$which = rand(3, 3);
if ($which == 1) { function pick($n, $m = 5) { return "one $n $m"; } function many() { return 1; } }
elseif ($which == 2) { function pick($n) { return "two $n"; } function many() { return 2; } }
elseif ($which == 3) { function pick($n, $k = 4 * 2) { return "three $n $k"; } function many() { return 3; } }
elseif ($which == 4) { function pick($n) { return 4; } function many() { return 4; } }
elseif ($which == 5) { function many() { return 5; } }
if ($which == 3) { function Deep($n) { return $n < 1 ? 0 : $n + deep($n - 1); } }
else { function DEEP($n) { return 'x'; } }
if ($which == 3) { function list_it($l, $v) { $l[] = $v; return count($l); } }
else { function list_it($l) { return 0; } }
function outer() { function late_one($x) { return $x * 2; } }
for ($i = 0; $i < 40; $i++) {
  $x = $i * 3; $y = $x - 1; $z = $x + $y; $w = $z * 2; $v = $w - 3; $u = $v + 1;
  echo pick($i), PICK($i, 1), pick(n: $i), many(), Deep($i), deep(3), list_it([1], $i), list_it([$i, 2, $u], pick(1)), "\n";
  if ($i == 7) { outer(); }
  if ($i > 7) { echo late_one($i), Late_One($u), "\n"; }
}
$t = 0;
for ($i = 0; $i < 30; $i++) { $a = $i + 1; $b = $a * 2; $c = $b - $a; $d = $c + $b; $t += $d; $t += $c; $t -= $a; if ($i > 5) { $t += late_one($d); } }
echo $t;
echo undefined_var_call($t);
function undefined_var_call($q) { return pick($nothing) . pick($q); }
echo "\n";
$k = rand(1, 1);
if ($k) { function counts() { return func_num_args(); } } else { function counts() { return -1; } }
$a = 0;
echo counts($a = 3, 2), $a, counts(), counts(1), counts($a, $a), counts($zz), "\n";
if (rand(1, 1) == 2) { function by_eval($a) { return "own $a"; } }
if (rand(1, 1) == 1) { eval('function by_eval($a, $b = 2) { return "eval $a $b"; }'); }
for ($i = 0; $i < 3; $i++) { echo by_eval($i), by_eval(a: 5), "\n"; }
