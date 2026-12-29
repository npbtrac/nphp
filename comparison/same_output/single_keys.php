<?php
// `[<key> => <value>]`: an array of one element, whose key says what it is
// (a list, a list with places before it, or a table).
function show($v, $p = "") { if ($v !== (array)$v) { if ($v === null) echo "null"; else echo $v === (string)$v ? "text " : "", $v; echo "\n"; return; } echo "[\n"; foreach ($v as $k => $i) { echo $p, $k === (string)$k ? "text " : "int ", $k, " => "; show($i, $p . " "); } echo $p, "]\n"; }
$k = [0, 1, 3, 7, 8, 20, -1, -5, 'a', 'abc', 'longer key than seven', '5', '-3', '05', '', 1.0, 2.5, true, false, null, PHP_INT_MAX];
foreach ($k as $i => $key) {
    $v = 'v' . $i;
    $x = @[$key => $v];
    $y = $x;
    if ($key !== PHP_INT_MAX) { $y[] = 1 + 0; show($y); }
    show($x); echo "\n";
    $x = @[$key => [$i, $v]];
    $x['z'] = 5; unset($x[$key]); $x[-9] = 2;
    if ($key !== PHP_INT_MAX) { $x[] = 3; }
    show($x); echo count($x), "\n";
    foreach (@[$key => $i] as $a => $b) { echo $a, ' ', $b, "\n"; }
    $x = @[$key => $x]; show($x);
}
$n = 3;
$x = ['a' => $x, ...[1, 2]]; show($x);
function f($p = [5 => 'x']) { $p[] = 3; return $p; }
show(f()); show(f([2 => 1]));
$q = 4; $x = [$q => $q++ + $q]; show($x); echo $q, "\n";
$x = [$undefined => 5]; show($x);
$x = [3 => $undefined]; show($x);
