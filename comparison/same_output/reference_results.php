<?php
// Functions that give a reference (`function &name()`), and what takes it or reads its value.
function &pick_item(&$list, $k) { return $list[$k]; } function &give_value(&$x) { return $x; } function keep_value($x) { return $x; } function add_number(&$x) { $x += 1; }
$l = [1, 2, 3]; $r = &pick_item($l, 1); $r = 'R'; echo $l[1], "\n"; unset($r);
$v = pick_item($l, 0); $v = 'no'; echo $l[0], "\n";
$x = 5; $y = &give_value($x); $y++; echo $x, "\n"; add_number(give_value($x)); echo $x, "\n"; add_number(pick_item($l, 2)); echo $l[2], "\n";
$p = &keep_value(5); echo $p, "\n";
function &give_number() { return 5; } $b = &give_number(); echo $b, "\n"; echo give_number(), "\n";
function &give_sum($q) { return $q + 1; } echo give_sum(1), "\n";
function &chain_value(&$x) { return give_value($x); } $c = &chain_value($x); $c = 'chained'; echo $x, "\n";
function &chain_copy(&$x) { return keep_value($x); } $d = &chain_copy($x); $d = 'd'; echo $x, "\n";
function &give_nothing() { } $n = &give_nothing(); echo $n === null ? 'null' : 'x', "\n"; function &return_nothing() { return; } $n = &return_nothing(); echo $n === null ? 'null' : 'x', "\n";
$f = 'give_value'; $z = &$f($x); $z = 'dyn'; echo $x, "\n"; $w = $f($x); $w = 'w'; echo $x, "\n"; $u = call_user_func('give_number'); echo $u, "\n"; $f = 'keep_value'; $z2 = &$f($x); echo $z2, "\n";
foreach (pick_item($l, 'arr') as &$e) { } echo count($l), "\n"; $l['arr'] = [1, 2]; foreach (pick_item($l, 'arr') as &$e) { $e *= 10; } unset($e); echo $l['arr'][0], $l['arr'][1], "\n";
$arr = [give_value($x), 'k' => give_value($x)]; $arr[0] = 'changed'; echo $x, "\n"; $l[9] = &give_value($x); $l[9] = 'el'; echo $x, "\n";
function &give_typed(&$x): int { return $x; } $s = '12'; $t = &give_typed($s); echo $s === 12 ? "int" : "other", $t === 12 ? "int" : "other", "\n"; $t = 9; echo $s, "\n";
echo give_value($x) . 'joined', give_value($x) === $x ? 'same' : 'diff', "\n"; give_value($x); if (give_value($x)) echo "yes\n"; function wrap_value(&$x) { return give_value($x); } $wr = wrap_value($x); $wr = 1; echo $x, "\n";
function &choose_value(&$a, $c) { return $c ? $a : $a; } $tr = &choose_value($x, 1); echo $tr, "\n"; function &give_local() { $v = [1]; return $v; } $lo = &give_local(); $lo[] = 2; echo count($lo), count(give_local()), "\n";
function &assign_value(&$a) { return $a = 'as'; } $as = &assign_value($x); echo $as, "\n"; $big = &pick_item($l, 'give_nothing'); echo count($l), "\n"; function &walk_down(&$n, $d) { if ($d) { return walk_down($n, $d - 1); } return $n; } $rc = &walk_down($x, 3); $rc = 'walk_down'; echo $x, "\n";
$l5 = [1]; $v5 = 2; $l5[0] = &$v5; unset($v5); $c5 = $l5; $c5[0] = 9; echo $l5[0], "\n"; $l6 = [&$v6]; unset($v6); $c6 = $l6; $c6[0] = 9; echo $l6[0] === null ? 'null' : 'shared', "\n"; $l7 = [1]; $r7 = &pick_item($l7, 0); unset($r7); $c7 = $l7; $c7[0] = 9; echo $l7[0], "\n"; pick_item($l7, 0); $c7 = $l7; $c7[0] = 9; echo $l7[0], "\n"; add_number($l7[0]); $c7 = $l7; $c7[0] = 9; echo $l7[0], "\n";
