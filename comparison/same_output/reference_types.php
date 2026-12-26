<?php
// Types of parameters by reference: a value the check changes is the
// variable's too.
function whole(int &$n) { $n++; return $n; }
function texts(string &$t, ?float &$f = null, $z = 1) { $t .= '!'; $f = $f + 1; return $t; }
function lists(array &$l, int|string $k = 'k') { $l[$k] = 1; return count($l); }
function any(mixed &$m) { $m = [$m]; }
function flag(bool &$b, float &$f) { return $b ? 'T' : 'F'; }
$a = '5'; echo whole($a), $a === 6 ? 'int' : 'other', "\n";
$b = 12; $f = 3; echo texts($b, $f), $b, $f === 4.0 ? 'float' : 'other', "\n"; echo texts($b), $b, "\n";
$l = []; $keep = $l; for ($i = 0; $i < 3000; $i++) { lists($l, $i); } echo count($l), count($keep), lists($l), "\n";
any($l); echo count($l), "\n"; $c = 1; $d = 2; echo flag($c, $d), $c === true ? 'bool' : 'other', $d === 2.0 ? 'float' : 'other', "\n";
$n = null; texts($a, $n); echo $n, $a, "\n";
$x = 7.0; $y = &$x; whole($x); echo $y === 8 ? 'int' : 'other', "\n";
function twice(int &$p, string &$q) { return ($p === 1 ? 'i' : 's') . ($q === '1' ? 's' : 'i'); } $t = 1; echo twice($t, $t), $t === '1' ? 's' : 'i', "\n";
function skips(int &$n, array &$k = [1], ?string &$z = null, float &$w = 1) { $k[] = $n; $z .= count($k); $w += 0.5; return $z . $w . func_num_args(); }
$v = "5"; echo skips($v), "\n"; $k = [1, 2]; echo skips($v, $k), count($k), "\n"; $z = 7; echo skips($v, $k, $z), $z, "\n"; $w = 3; echo skips($v, $k, $z, $w), $w, $v === 5 ? 'int' : 'no', "\n";
for ($i = 0; $i < 5000; $i++) { skips($i, $k); } echo count($k), "\n";
