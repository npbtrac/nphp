<?php
function bump(&$x) { $x++; return $x; }
$add = fn($s) => $s + 1; $n = 5; $name = 'add';
echo $add($n), $n, "\n";
$$name = 'bump'; echo $add($n), $n, "\n";
$key = 'add'; $GLOBALS[$key] = fn($s) => $s; echo $add($n), $n, "\n";
extract(['add' => 'bump']); echo $add($n), $n, "\n";
$t = [1 => 'bump'] + [2 => 'x']; echo $t[1]($n), $n, "\n";
$q = ['x'] + ['a', 'bump']; echo $q[1]($n), $n, "\n";
foreach (['bump'] as $$name) { echo $add($n), $n, "\n"; }
function in_scope() { $f = 'strlen'; $k = 'f'; $z = 1; $$k = 'bump'; $f($z); echo $z, "\n"; $$k = rand(1, 1); $g = fn($a) => $a * 2; echo $g($z), $z, "\n"; }
in_scope();
