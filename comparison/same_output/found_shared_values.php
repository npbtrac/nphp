<?php
// A variable found by its name given to `&$parameter`, and to functions
// that give a reference.
function add_a(&$p, $q = 1) { $p += $q; }
$a = 1; $n = 'a'; add_a($$n); add_a($$n, 5); echo $a, "\n";
function t_a() { $n = 'loc'; $loc = 3; add_a($$n); echo $loc, "\n"; $u = 'nw'; add_a($$u); echo $nw, "\n"; add_a(${'o' . 'p'}); echo $op; }
t_a();
$r = &$GLOBALS['a']; $r = 50; echo $a, "\n";
function s_a() { $q = &$GLOBALS['a']; $q++; $z = &$GLOBALS['zz']; $z = 9; add_a($GLOBALS['a'], 100); }
s_a(); echo $a, $zz, "\n";
$GLOBALS['k'] = 4; $key = 'k'; $kk = &$GLOBALS[$key]; $kk = 6; echo $k, "\n";
$x = 1; $y = 5; $GLOBALS['x'] = &$y; $y = 6; echo $x, "\n";
function &pick_c($n) { global $$n; return $$n; }
$a = 1; $r = &pick_c('a'); $r = 9; echo $a, "\n"; $q = 'tt'; $$q = &pick_c('a'); $tt++; echo $a, "\n"; $$q = &pick_c('fresh'); $tt = 'f'; echo $fresh, $a, "\n";
function plain_c() { return 5; } $$q = &plain_c(); echo $tt, $fresh, "\n";
function deep_c($d, $n) { if ($d == 0) { return; } $v = $n . $d; global $$v; $$v = $d; deep_c($d - 1, $n); $$v += 10; } deep_c(5, 'z'); echo $z1, $z2, $z3, $z4, $z5, "\n";
function loop_c($n) { global $$n; for ($i = 0; $i < 1000; $i++) { $$n += $i; $total = $total ?? 0; $total += $i; } return $total; } $sum = 0; echo loop_c('sum'), ' ', $sum, "\n";
function ex_c() { $n = 'made'; global $$n; $$n = 3; echo compact('made')['made']; extract(['made' => 4]); echo $made ?? 'none', ' '; $c = $GLOBALS['made']; echo $c, "\n"; } ex_c(); echo $made, "\n";
function ex2_c() { $n = 'made2'; global $$n; $$n = 3; extract(['made2' => 4]); echo $$n, "\n"; $all = get_defined_vars(); $$n = 8; echo $all['made2'], "\n"; } ex2_c(); echo $made2, "\n";
$f = function ($n) { global $$n; $$n = 'closure'; }; $f('cc'); echo $cc, "\n"; $g = fn($n) => $$n ?? 'no'; echo $g('n'), "\n";
