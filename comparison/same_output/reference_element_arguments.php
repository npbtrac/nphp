<?php
// Elements given to parameters by reference, those that are not there yet too.
function join_items($s, $l) { $o = ''; foreach ($l as $k => $v) $o .= ($o === '' ? '' : $s) . $k . '=' . ((array) $v === $v ? '[' . join_items(',', $v) . ']' : ($v === null ? 'null' : $v)); return $o; } function add_number(&$x, $n = 1) { $x += $n; } function put_value(&$x, $v) { $x = $v; return $v; } function keep_value($x) { return $x; } function take_only(&$x) {}
$l = [1, 2, [3, 4]]; add_number($l[0]); add_number($l[2][1], 5); echo join_items(',', $l), "\n";
$l = []; put_value($l[], 'new'); put_value($l['a']['b'], 7); put_value($l['a'][], 8); echo join_items(',', $l), "\n"; put_value($l[][2], 'deep'); echo join_items(',', $l), "\n";
$l = [1]; take_only($l[3]); take_only($l['k']['j']); echo join_items(',', $l), "\n";
$l = [5, 6]; $c = $l; add_number($l[0], 10); echo join_items(',', $l), ' ', join_items(',', $c), "\n";
$f = rand(1, 1) ? 'add_number' : 'keep_value'; $l = [1, 'q' => [2]]; $f($l[0]); $f($l['q'][0], 7); echo join_items(',', $l), "\n"; $f = 'keep_value'; echo $f($l[0]), $f($l['q'][0]), "\n"; echo @$f($l['none']), join_items(',', $l), "\n";
$i = 0; $l = [1, 2, 3]; add_number($l[$i++]); add_number($l[$i++]); echo $i, join_items(',', $l), "\n"; $f = 'add_number'; $f($l[$i++], 4); $f = 'keep_value'; $f($l[--$i]); echo $i, join_items(',', $l), "\n";
function swap_values(&$a, &$b) { $t = $a; $a = $b; $b = $t; } $l = [1, 2, 3]; swap_values($l[0], $l[2]); echo join_items(',', $l), "\n"; $z = 'zz'; swap_values($z, $l[1]); echo $z, join_items(',', $l), "\n"; swap_values($l[0], $l[0]); echo join_items(',', $l), "\n";
function sort_list(&$list) { $n = count($list); for ($i = 0; $i < $n; $i++) for ($j = $i + 1; $j < $n; $j++) if ($list[$j] < $list[$i]) swap_values($list[$i], $list[$j]); } $l = []; for ($i = 0; $i < 12; $i++) $l[] = $i * 7 % 13; sort_list($l); echo join_items(',', $l), "\n"; $w = ['in' => [3, 1, 2]]; sort_list($w['in']); echo join_items(',', $w), "\n";
$s = 'text'; function set_first(&$c) { $c = 'X'; } try_element(); function try_element() { $u = 5; set_first($v[0]); echo $v[0], "\n"; }
function walk_tree(&$node, $depth) { if ($depth === 0) { $node = 'leaf'; return; } walk_tree($node['l'], $depth - 1); walk_tree($node['r'], $depth - 1); } walk_tree($tree, 3); echo join_items(',', $tree), "\n"; walk_tree($tree['l']['l'], 1); echo join_items(',', $tree['l']), "\n";
$g = ['x' => 1]; add_number(n: 5, x: $g['x']); echo $g['x'], "\n"; function bump_all(&$a) { foreach ($a as $k => $v) { add_number($a[$k]); } } $h = ['a' => 1, 'b' => 2, 9 => 3]; bump_all($h); echo join_items(',', $h), "\n";
foreach ($none as &$v) { echo 'never'; } echo "after\n"; echo $none === null ? 'null' : 'other', "\n";
$str = 'abc'; echo keep_value($str[1]), "\n"; set_first($str[1]);
