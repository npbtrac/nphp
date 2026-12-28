<?php
// Names worked out while the script runs in functions with `global $$name`,
// and in which order PHP reads the name and the value of `$$name = ...`.
$total = 1; $text = 'a'; $list = [1, 2]; $own = 'global own'; $n = 'global n'; $gone = 5;
function add_to_a($n, $by) { global $$n; $$n += $by; $$n = $$n; return $$n; }
echo add_to_a('total', 2), add_to_a('total', 3), "\n";
function join_to_a($n, $by) { global $$n; $$n .= $by; echo $$n, "\n"; }
join_to_a('text', 'b'); join_to_a('text', 'c'); join_to_a('fresh', 'x'); join_to_a('fresh', 'y');
function push_to_a($n, $by) { global $$n; $$n[] = $by; $$n['k'] = $by; foreach ($$n as $k => $v) { echo $k, '=', $v, ' '; } echo count($$n), "\n"; }
push_to_a('list', 3); push_to_a('list', 4); push_to_a('made', 1);
function own_name_a($n) { $own = 'local'; global $$n; $$n = 'written'; echo $own, '|', $n, "\n"; }
own_name_a('own'); own_name_a('n'); own_name_a('other'); echo $own, '|', $n, '|', $other, "\n";
function own_later_a($n) { global $$n; $$n = 'w2'; echo isset($own) ? $own : 'unset', "\n"; }
own_later_a('own'); own_later_a('nothing'); echo $own, $nothing, "\n";
function special_a($n) { global $$n; $$n = 1; echo 'ok ', isset($$n) ? 'y' : 'n', "\n"; }
special_a(12); echo ${'12'}, "\n"; special_a(1.5); special_a(true); special_a(null); special_a(''); special_a('$n'); special_a('a b'); special_a("x\0y");
function loop_all_a($names) { foreach ($names as $name) { global $$name; echo $name, ':', isset($$name) ? 'set' : 'null', ' '; $$name ??= 'filled'; echo $$name ?: 'empty'; echo "\n"; } }
loop_all_a(['total', 'nowhere', 'text', 'names', 'name']); loop_all_a(['nowhere', 'total']);
echo $nowhere, "\n";
function in_if_a($n, $c) { if ($c) { global $$n; $$n = $c; } else { echo "none\n"; } return isset($$n); }
echo in_if_a('zz', 3) ? "t" : "f"; echo in_if_a('zz', 0) ? "t" : "f"; echo $zz, "\n";
function recur_a($n, $d) { global $$n; $$n++; if ($d) { recur_a($n, $d - 1); } return $$n; }
$count = 0; echo recur_a('count', 5), $count, "\n";
function share_it_a($n) { global $$n; $x = &$$n; $x = 'by x'; unset($x); return $$n; }
echo share_it_a('total'), $total, "\n";
function give_a(&$r) { $r = 'given'; }
function pass_it_a($n) { global $$n; give_a($$n); echo $$n, "\n"; }
pass_it_a('total'); echo $total, "\n"; pass_it_a('total');
$linked = 1; $alias = &$linked; echo add_to_a('alias', 4), $linked, "\n";
unset($total); echo add_to_a('total', 2) , $total, "\n";
$a = 1; $b = [3];
function quiet_b($n) { global $$n; echo @$$n, "\n"; echo $$n['q'] ?? 'none', "\n"; echo empty($$n) ? 'e' : 'f', "\n"; }
quiet_b('a'); quiet_b('b2'); quiet_b('b');
function two_b($n, $m) { global $$n; global $$m; $$n = 1; $$m = 2; }
two_b('p', 'q'); echo $p, $q, "\n";
function changed_b($n) { global $$n; $$n = 5; $n = 'zed'; $$n = 6; return $zed; }
echo changed_b('a'), $a, "\n";
function gone_b($n) { global $$n; unset($$n); echo isset($$n) ? 'y' : 'n'; $$n = 9; }
gone_b('a'); echo $a, "\n";
function dead_b($n) { global $$n; return $$n + 1; }
echo dead_b('undefd'), "\n"; echo dead_b('b3') . "\n";
function gen_b($n) { global $$n; $f = fn() => 1; echo $f(), $$n, "\n"; }
gen_b('a');
function sw_b($n, $k) { global $$n; switch ($k) { case 1: $$n = 'one'; break; default: $$n = 'def'; } for ($i = 0; $i < 3; $i++) { if ($i == 1) continue; $$n .= $i; } while ($$n < "one012---" && $$n !== "one02---" && $$n !== "def02---") { $$n .= '-'; } return; }
sw_b('a', 1); echo $a; sw_b('a', 2); echo $a, "\n";
function arr_b($n) { global $$n; [$$n, $o] = [1, 2]; echo $o, $$n; foreach ([7, 8] as $$n) { echo $$n; } $$n *= 2; $$n = -$$n; echo $$n--, --$$n, "\n"; }
arr_b('a'); echo $a, "\n";
function txt_b($n) { global $$n; $$n = 'hello'; $$n[0] = 'J'; echo $$n[1], $$n, "{$$n}", "\n"; }
txt_b('a');
function keep_stat_b($n) { static $c = 0; global $$n; $c++; $$n = $c; }
keep_stat_b('a'); keep_stat_b('a'); echo $a, "\n"; keep_stat_b('c'); echo $c, "\n";
txt_b([1]);
function num_c($v) { return (int) $v % 1000; }
function change_c(&$p, $v) { $p = $v; return 'v' . $v; }
function f_c() { $n = 'q'; $z = &$n; unset($n); $$n = num_c($c); $$n = $c; $$n .= $c; $$n .= num_c($c); $$n = &$$m; $z = &$c; $$n = $c; unset($c); $$n .= $c; echo $$n = $c; }
f_c();
$n = 1; $z = &$n; unset($n); $$n = num_c($c); $$n = $c; $$n .= $c; $$n += num_c($c); $y = &$c; unset($c); $$n .= $c; $$n = $c; $$n = &$$m;
$n = 'a'; $a = 1; $b = 2;
$$n = change_c($n, 'b'); echo $a, $b, "\n";
$n = 'a'; $$n .= change_c($n, 'b'); echo $a, $b, "\n";
$n = 'a'; echo $$n = change_c($n, 'b'), $a, $b, "\n";
$n = 'a'; $$n = &$list[change_c($n, 'b')]; $b = 5; echo $a, $b, $list['vb'], "\n";
$n = 'a'; $a = 'one'; $$n = $n; echo $a, "\n"; $$n .= $n; echo $a, "\n";
function num_d($v) { return (int) $v % 1000; }
function f_d() { $n = 'q'; $z = &$n; unset($n); $$n = num_d($c); }
f_d();
$n = 1; $z = &$n; unset($n); $$n = num_d($c);
unset($m); $$m = num_d($c);
