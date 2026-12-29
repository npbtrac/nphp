<?php
// Epic 21, story 2: settings joined again and again, each result written
// over the one before it (array_renewals.rs), and what must not be: arrays
// something else holds, results that are given to the next call, and other
// keys than before.
function show($v, $d = 0) { if ($v === (array)$v) { echo '['; foreach ($v as $k => $x) { echo $k, '='; show($x, 1); echo ','; } $v[] = 'n'; foreach ($v as $k => $x) {} echo 'n', $k, ']'; } else echo $v ?? 'null'; if (!$d) echo "\n"; }
$s = ['size' => ['width' => 10, 'height' => 20], 'names' => ['first', 'second'], 'level' => 3, 'colors' => ['text' => 'black']];
$x = null; $y = null;
for ($i = 0; $i < 4; $i++) {
  $c = ['size' => ['height' => $i], 'names' => ['n'.$i], 'level' => $i];
  $x = array_replace_recursive($s, $c); show($x);
  $y = array_merge_recursive($s, $c); show($y);
}
for ($i = 0; $i < 3; $i++) { $x = array_replace_recursive($s, $x); show($x); $x = array_replace_recursive($x, ['level' => $i, 'size' => ['width' => $i]]); show($x); }
for ($i = 0; $i < 3; $i++) { $x = array_merge_recursive($s, $s); show($x); $keep = $x['size']; $x = array_merge_recursive($s, $c); show($x); show($keep); }
for ($i = 0; $i < 3; $i++) { $x = array_replace_recursive(['a' => ['b' => 1, 'c' => 2]], ['a' => ['b' => $i]]); $x = array_replace_recursive($x['a'], ['b' => 'z'.$i]); show($x); }
$z = ['q' => ['a' => 1, 'b' => 2], 'r' => ['a' => 5, 'b' => 6]];
for ($i = 0; $i < 3; $i++) { $t = $z; $z = array_replace_recursive($z['q'] + ['q' => 4, 'r' => 3], ['a' => $i]); show($z); $z = $t; $z = ['q' => array_replace_recursive($z['r'], $z['q']), 'r' => $z['q']]; show($z); }
$n = [1, [2, 3], [4 => 5]];
for ($i = 0; $i < 3; $i++) { $x = array_replace_recursive($n, [$i, [9]]); show($x); $x = array_replace_recursive($n, [$i, 5, [4 => 1]]); show($x); $x = array_merge_recursive($n, [$i]); show($x); $x = array_replace_recursive($n, [2 => [4 => $i]]); show($x); }
unset($n[1][1]);
for ($i = 0; $i < 3; $i++) { $x = array_merge_recursive(['k' => $n[1]], ['k' => [$i]]); show($x); $x = array_merge_recursive(['k' => [1 => 2]], ['k' => $i]); show($x);}
for ($i = 0; $i < 3; $i++) { $x = array_merge_recursive(['k' => null, 'l' => [], 'm' => 1], ['k' => null, 'l' => $i, 'm' => []]); show($x); }
$p = ['x' => 1, 5 => 2]; unset($p[5]); $x = array_merge($p, ['y' => 1]); show($x); $x = array_replace($p, ['y' => 1]); show($x); $x = array_merge_recursive($p, ['y' => 1]); show($x); $x = array_replace_recursive($p, ['y' => 1]); show($x); $x = array_merge_recursive(['a' => $p], ['a' => $p]); show($x);
$x = array_merge([], $p); show($x); $x = array_merge($p, []); show($x); $x = array_merge($p); show($x);
$l = [1, 2, 3]; unset($l[2]); $x = array_merge($l, []); show($x); $x = array_merge([], $l); show($x); $x = array_merge($l); show($x); $x = array_replace($l, [5]); show($x); $x = array_merge_recursive(['a' => $l], ['a' => [7]]); show($x);
$g = ['a' => ['v' => 1], 'b' => 2];
function change($i) { global $g; $g = array_replace_recursive($g, ['a' => ['v' => $i]]); show($g); }
for ($i = 0; $i < 3; $i++) change($i);
$big = []; for ($i = 0; $i < 20; $i++) $big['k' . $i] = ['v' => $i];
for ($i = 0; $i < 3; $i++) { $x = array_replace_recursive($big, ['k3' => ['v' => 'z']]); show($x); }
$once = 0; foreach ($x as $k => &$ref) { if ($k === "k5" && !$once++) { $x = array_replace_recursive($big, ["k3" => ["v" => "y"]]); } } unset($ref); show($x);
