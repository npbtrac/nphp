<?php
// More uses of what a function gives by reference: in values, loops, arrays and other calls.
function join_items($s, $l) { $o = ''; foreach ($l as $v) { $o .= ($o === '' ? '' : $s) . $v; } return $o; } function &pick_item(&$l, $k) { return $l[$k]; } function add_number(&$x) { $x .= '+'; } function keep_value($x) { return $x; } function &give_made($n) { $v = $n; return $v; } function &pick_again(&$l, $k) { return pick_item($l, $k); } function &choose_value(&$x) { return $x ? $x : $x; } function &give_nothing() { } function &return_nothing() { return; } function make_list() { return [1, 2]; }
$l = ['a' => 1, 'b' => 2]; $r = &pick_again($l, 'a'); $r = 5; echo join_items(',', $l), "\n";
$l = ['a' => 1]; $n = 'pick_item'; $r = &$n($l, 'a'); $r = 6; echo join_items(',', $l), "\n";
$l = ['a' => 1]; $n = 'pick_item'; $r = $n($l, 'a'); $r = 6; echo join_items(',', $l), "\n";
$l = ['a' => 1]; $r = &pick_item(l: $l, k: 'a'); $r = 7; echo join_items(',', $l), "\n";
$l = ['a' => 1]; $r = &pick_item(...[&$l, 'a']); $r = 7; echo join_items(',', $l), "\n";
$l = ['a' => 1]; foreach ([1, 2, 3] as $i) { $x = pick_item($l, 'a') + pick_item($l, 'a'); $r = &pick_item($l, 'a'); $r += $x; unset($r); } $c = $l; $c['a'] = 0; echo $l['a'], "\n";
$x = 'q'; $r = &choose_value($x); $r = 1; echo $x, "\n";
$r = &give_nothing(); echo $r === null ? 'null' : 'other', "\n"; $r = &return_nothing(); give_nothing(); return_nothing();
foreach (give_made(3) as &$v) { } echo "end\n";
foreach (make_list() as &$v) { $v++; echo $v; } echo "end\n";
$i = 0; $s = 0; while ($i < 5) { $v = &give_made($i); $v++; $s += $v; $i++; } echo $s, "\n";
$l = [1, 2]; $m = []; $m['x']['y'] = &pick_item($l, 1); $m['x']['y'] = 'zz'; echo join_items(',', $l), "\n"; echo $l[0] = &pick_item($m['x'], 'y'), "\n"; $l[1] = 3; echo $m['x']['y'], $l[0], "\n";
$l = [1, 2]; echo "in {$l[0]} " . pick_item($l, 0) . (pick_item($l, 1) ? 'yes' : 'no'), "\n"; if (pick_item($l, 0) == 1) { echo "eq\n"; } echo pick_item($l, 0) ?? 'x', "\n";
$l = [[1, 2], 3]; echo pick_item($l, 0)[1], "\n"; echo count(pick_item($l, 0)), "\n"; $z = pick_item($l, 0); $z[] = 1; echo count($l[0]), "\n";
$l = [1, 2]; $a = [pick_item($l, 0), pick_item($l, 1), 'k' => give_made(4)]; $a[1] = 8; $a[0] = 9; echo join_items(',', $l), join_items(',', $a), "\n";
$l = [1]; echo match (pick_item($l, 0)) { 1 => 'one', default => 'def' }, "\n"; switch (pick_item($l, 0)) { case 1: echo "sw\n"; }
$l = [5]; $q = &keep_value($l[0]); $q = 1; echo $l[0], "\n"; $w = []; $w['a'] = &keep_value(1); echo $w['a'], "\n"; $w['b'] = &keep_value(2); echo $w['b'], "\n";
$l = ['k' => 'v']; add_number(pick_item($l, 'k')); echo $l['k'], "\n"; add_number(keep_value('x')); $n = 'add_number'; $n(pick_item($l, 'k')); echo $l['k'], "\n"; $n(keep_value('x')); $m = 'pick_item'; $n($m($l, 'k')); echo $l['k'], "\n"; add_number($m($l, 'k')); echo $l['k'], "\n";
$l = ['k' => 'v']; function read_twice(&$l) { mark_value(pick_item($l, 'k')); $r = &pick_item($l, 'k'); $r .= '!'; return $r; } function mark_value(&$x) { $x .= 's'; } echo read_twice($l), $l['k'], "\n";
$l = ['k' => 'v']; echo call_user_func_array('pick_item', [&$l, 'k']), "\n"; pick_item($l, 'zz'); echo count($l), "\n";
function &count_number(int $n): int { if ($n > 3) { $z = 'x'; return $z; } $z = $n; return $z; } $r = &count_number(2); echo $r, "\n"; $r = &count_number(5);
function &walk_down(&$l, $n) { if ($n == 0) { return $l; } return walk_down($l['c'], $n - 1); } $t = []; $r = &walk_down($t, 3); $r = 'leaf'; echo $t['c']['c']['c'], "\n"; $q = walk_down($t, 1); echo count($q), "\n";
