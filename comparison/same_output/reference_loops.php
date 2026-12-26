<?php
// `foreach` by reference: over lists, arrays with keys, what is no array, and lists taken apart.
function join_items($s, $l) { $o = ''; foreach ($l as $v) $o .= ($o === '' ? '' : $s) . ((array) $v === $v ? 'A' : $v); return $o; }
$l = [1, 2, 3];
foreach ($l as &$v) { $v = $v * 2; } echo join_items(',', $l), "\n"; $v = 'tail'; echo join_items(',', $l), "\n"; unset($v);
foreach ($l as $k => &$v) { $v .= $k; } unset($v); echo join_items(',', $l), "\n";
$t = ['a' => 1, 'b' => 2, 5 => 3]; foreach ($t as $k => &$v) { $v = "$k:$v"; } unset($v); echo join_items(',', $t), "\n";
foreach ($t as $k => &$v) { if ($k === 'b') break; $v = 'x'; } echo join_items(',', $t), "\n"; $v = 'last'; echo join_items(',', $t), "\n"; unset($v);
$g = [1, 2, 3]; $n = 0; foreach ($g as &$v) { if ($n < 3) $g[] = $v * 10; $n++; } unset($v); echo join_items(',', $g), " $n\n";
$g = [1, 2, 3, 4]; foreach ($g as $k => &$v) { if ($k == 0) unset($g[1]); echo $v, ' '; } unset($v); echo count($g), "\n";
$c = [1, 2, 3]; foreach ($c as &$v) { $copy = $c; $v = $v + 1; } unset($v); echo join_items(',', $c), '|', join_items(',', $copy), "\n";
$nest = [[1, 2], [3, 4]]; foreach ($nest as &$row) { foreach ($row as &$cell) { $cell *= 10; } unset($cell); } unset($row); echo join_items(',', $nest[0]), join_items(',', $nest[1]), "\n";
$deep = ['x' => [1, 2]]; foreach ($deep['x'] as &$v) $v++; unset($v); echo join_items(',', $deep['x']), "\n";
foreach ($none as &$v) { echo 'never'; } echo "after\n";
$five = 5; foreach ($five as &$v) { echo 'never'; } echo $five, "after\n";
foreach ([1, 2] as &$v) { $v++; echo $v; } unset($v); echo "\n";
function make_list() { return [4, 5]; } foreach (make_list() as &$v) { $v++; echo $v; } unset($v); echo "\n";
function find_first(array $l) { foreach ($l as $k => &$v) { if ($v > 1) return $k; $v = 0; } return 'none'; } echo find_first([1, 1, 2, 3]), find_first([0]), find_first([]), "\n";
function add_number(array $l) { foreach ($l as &$v) { $v++; } return $l; } $o = [1, 2]; echo join_items(',', add_number($o)), join_items(',', $o), "\n";
$a = [1, 2, 3]; $h = []; foreach ($a as &$h[]) { } $h[1] = 'h'; echo join_items(',', $a), count($h), "\n";
$a = [1, 2, 3]; foreach ($a as &$z['k']) { $z['k'] *= 2; } unset($z); echo join_items(',', $a), "\n";
$p = [[1, 2], [3, 4]]; foreach ($p as [&$x, $y]) { $x += $y; } unset($x); echo $p[0][0], $p[1][0], "\n";
$p = [['a' => 1, 'b' => [5, 6]]]; foreach ($p as $k => ['a' => &$x, 'b' => [, &$y]]) { $x = 'A'; $y = "B$k"; } unset($x, $y); echo $p[0]['a'], $p[0]['b'][1], "\n";
$w = [1, 2, 3]; foreach ($w as $k => &$v) { if ($k == 1) { $w = 'gone'; } echo $v; } unset($v); echo $w, "\n";
$w = [1, 2, 3]; $cnt = 0; foreach ($w as $k => &$v) { if ($k == 0 && $cnt++ == 0) { $w = [7, 8]; } echo $v; if ($cnt > 9) break; } unset($v); echo join_items(',', $w), "\n";
$arr = [1, 2, 3]; foreach ($arr as &$v) {} foreach ($arr as $v) {} echo join_items(',', $arr), "\n"; unset($v);
$list = [3, 4]; [&$one, $two] = $list; $one = 'one'; $two = 'two'; echo join_items(',', $list), "\n";
['q' => &$q, 'r' => [&$r]] = $fresh; $q = 1; $r = 2; echo $fresh['q'], $fresh['r'][0], "\n";
$pair = [1, [2, 3]]; $res = ([$m, [, &$mm]] = $pair); $mm = 'mm'; echo $pair[1][1], count($res), "\n"; list(&$aa, , &$cc) = $trio; $cc = 3; echo count($trio), "\n";
$i = 0; $e = [1, 2, 3, 4]; foreach ($e as &$v) { $i++; if ($i % 2) continue; $v = 'c'; } unset($v); echo join_items(',', $e), "\n";
$o1 = [1, 2]; foreach ($o1 as &$v1) { foreach ($o1 as &$v2) { $v2++; } } unset($v1, $v2); echo join_items(',', $o1), "\n";
foreach ($o1 as $k => &$k) { echo $k; } unset($k); echo "\n"; $m1 = ['x' => 1, 'y' => 2]; $ref = &$m1; foreach ($ref as $k => &$v) { $v = $k; } unset($v); echo join_items(',', $m1), "\n";
for ($big = [], $j = 0; $j < 100; $j++) $big["k$j"] = $j; foreach ($big as $k => &$v) { if ($v % 3) unset($big[$k]); else $big["n$k"] = -3; if (count($big) > 200) break; } unset($v); $sum = 0; foreach ($big as $v) $sum += $v; echo count($big), ' ', $sum, "\n";
