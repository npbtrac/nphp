<?php
// `...` and `call_user_func_array` with parameters by reference, and `&...$rest`.
function join_items($s, $l) { $o = ''; foreach ($l as $k => $v) $o .= ($o === '' ? '' : $s) . $k . '=' . ((array) $v === $v ? '[' . join_items(',', $v) . ']' : ($v === null ? 'null' : $v)); return $o; } function add_number(&$x, $n = 1) { $x += $n; } function put_value(&$x, $v) { $x = $v; return $v; } function keep_value($x) { return $x; } function take_only(&$x) {}
$l = [1, 2, 3]; add_number(...$l); echo join_items(',', $l), "\n"; $c = $l; add_number(...$l); echo join_items(',', $l), ' ', join_items(',', $c), "\n";
$f = 'add_number'; $f(...$l); echo join_items(',', $l), "\n"; $f = 'keep_value'; echo $f(...$l), "\n"; $f = 'add_number'; $f(...[5, 6]); $n = 4; $f($n, ...[10]); echo $n, "\n"; add_number($n, ...[1]); echo $n, "\n"; add_number(...[7, 8]);
function mark_three(&$a, $b, &$c) { $a .= 'A'; $b .= 'B'; $c .= 'C'; } $x = 'x'; $l = ['p', 'q']; mark_three($x, ...$l); echo $x, join_items(',', $l), "\n"; $m = ['m']; $o = ['o1', 'o2']; mark_three(...$m, ...$o); echo join_items(',', $m), join_items(',', $o), "\n"; $w = ['in' => ['r', 's', 't']]; mark_three(...$w['in']); echo join_items(',', $w), "\n";
function raise_all(&...$rest) { foreach ($rest as &$r) $r++; return count($rest); } $a = 1; $b = 2; echo raise_all($a, $b), $a, $b, "\n"; $l = [5, 6, 7]; echo raise_all(...$l), join_items(',', $l), "\n"; echo raise_all($a, ...$l), $a, join_items(',', $l), "\n"; echo raise_all(), "\n"; raise_all($l[0], $l['new'], $none); echo join_items(',', $l), $none, "\n";
function fill_named(&$first, &...$others) { $first = 'F'; $others[0] = 'O0'; $others[] = 'more'; $others = null; } $q = $r = $s = 0; fill_named($q, $r, $s); echo $q, $r, $s, "\n"; $g = 'fill_named'; $q = $r = 0; $g($q, $r); echo $q, $r, "\n"; $l = [1, 2, 3]; $g(...$l); echo join_items(',', $l), "\n";
$arr = [1, 2]; call_user_func_array('add_number', $arr); echo join_items(',', $arr), "\n"; $v = 3; $arr = [&$v, 2]; call_user_func_array('add_number', $arr); echo $v, join_items(',', $arr), "\n"; call_user_func_array('raise_all', [&$v, 5, &$v]); echo $v, "\n"; call_user_func_array('keep_value', [&$v]); call_user_func_array('fill_named', [1, &$v, 2]); echo $v, "\n";
$l = [1, 2]; $e = 'mark_three'; $l = [1, 2, 3]; $rl = &$l[0]; call_user_func_array($e, $l); echo join_items(',', $l), "\n";
function show_arguments(&...$z) { $z[0] = 'changed'; $t = func_get_args(); return join_items(',', $t); } $v = 'v'; echo show_arguments($v, $q), $v, "\n";
function give_value() { return 5; } raise_all(give_value()); add_number(give_value()); $h = 'raise_all'; $h(give_value());
for ($i = 0; $i < 3; $i++) { $l = [$i]; raise_all(...$l); echo $l[0]; } echo "\n";
$l = ['k' => 1]; echo count($l), "\n"; $sp = [1, [2, 3]]; function deep_put(&$a, &$b) { $b[] = $a; $a = 'top'; } deep_put(...$sp); echo join_items(',', $sp), "\n";
keep_value(...$undefined);
