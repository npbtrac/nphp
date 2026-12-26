<?php
// When a variable used with `&` is read: PHP reads a variable alone when
// the step that uses it runs, so what is worked out before that step may
// change it (epic 19, story 3).
function bump(&$a) { $a += 10; return $a; }
function put(&$a, $v) { $a = $v; return $v; }
function lose(&$a) { echo "<lost>"; return 1; }
function two($a, $b) { return "$a/$b"; }
$x = 1; $y = &$x;
echo $x + bump($x), "\n";
$x = 1; echo $x . '-' . bump($x), "\n";
$x = 1; echo $x + ($x = 5), "\n";
$x = 1; echo $x + $x++, "\n";
$x = 1; $l = [$x, bump($x), $x]; echo $l[0], ",", $l[1], ",", $l[2], "\n";
$x = 1; echo $x < bump($x) ? 'less' : 'not', "\n";
$x = 1; echo $x == bump($x) ? 'same' : 'not', "\n";
$x = 1; $r = $x * 2 + bump($x) * $x; echo $r, "\n";
$x = 1; echo "$x " . bump($x) . " $x\n";
$x = [1,2]; echo $x[0] + bump($x[0]), "\n";
$i = 0; $j = &$i; $q = [5,6,7]; echo $q[$i] + $q[$i++] + $q[$i], "\n";
$x = 1; echo two($x, bump($x)), "\n";
$x = 1; echo $x === ($x = 2) ? 'yes' : 'no', "\n";
$x = 1; $z = $x ?: bump($x); echo $z, "\n";
$x = 1; $y = &$x; $k = 0; $kk = &$k; $l = [10, 20, 30, [1, 2, 3]]; $ll = &$l; $n = 'a'; $nn = &$n;
echo $l[$k] + $l[put($k, 2)] + $l[$k], "\n"; $k = 0;
echo $l[put($k, 3)][$k = 1], "\n"; $k = 3;
echo $l[$k][put($k, 2)] ?? 'none', "\n"; $k = 3;
echo isset($l[$k][put($k, 1)]) ? 'set' : 'unset', "\n"; $k = 0;
$l[$k] = put($k, 1); echo $l[0], $l[1], "\n"; $k = 0;
$l[$k] += put($k, 2); echo $l[0], ' ', $l[2], "\n"; $k = 0;
$l[$k][put($k, 3)] ?? 0; $k = 3;
$l[$k][$k] = put($k, 3); echo $l[3][3], "\n"; $k = 7;
$l[$k] ??= put($k, 8); foreach ($l as $i => $v) { echo $i, $i == 3 ? "" : $v, ' '; } echo "\n"; $k = 1;
$m = [$k => put($k, 5), $k => 1]; foreach ($m as $i => $v) echo "$i=$v ";
echo "\n"; $k = 1; $m = ["a$k" => put($k, 5), $k => $k]; foreach ($m as $i => $v) echo "$i=$v ";
echo "\n"; $x = 1; $r = "$x" . put($x, 2); echo $r, "\n"; $x = 1; $r = "$x{$l[put($x, 0)]}"; echo $r, "\n";
$x = 1; $r = $x . put($x, 2) . $x; echo $r, "\n"; $x = 1; $r = $x . 'a' . put($x, 2) . $x; echo $r, "\n";
$x = 1; $r = 'a' . $x . put($x, 2) . $x; echo $r, "\n";
$x = 1; $x .= put($x, 3); echo $x, "\n"; $x = 1; $x += put($x, 3); echo $x, "\n"; $x = 1; $x = $x - put($x, 3); echo $x, "\n";
$x = 1; echo match ($x) { put($x, 2) => 'two', put($x, 2) + 0 => 'again', default => 'no' }, "\n";
$x = 1; echo match (true) { $x == put($x, 2) => 'two', default => 'no' }, "\n";
$x = 1; switch ($x) { case put($x, 5): echo 'five'; break; case 1: echo 'one'; break; case put($x, 6) - 1: echo 'late'; break; default: echo 'none'; } echo "\n";
$x = 1; if ($x < put($x, 1)) echo "lt\n"; else echo "ge\n"; $x = 1; if ($x <= put($x, 3) && $x > 2) echo "ok\n";
$x = 1; echo $x <=> put($x, 1), $x % put($x, 3), $x ** put($x, 2), "\n"; $x = 6; echo -$x * put($x, 2), "\n";
$x = true; echo ($x xor put($x, false)) ? "T" : "F"; echo "\n";
$x = 5; $z = ($x = 2) + $x; echo $z, "\n"; $x = 5; $z = $x + ($x = 2); echo $z, "\n"; $x = 5; $z = $x + $x-- - --$x; echo $z, "\n";
$x = 3; $z = ($x ?? 1) + put($x, 4); echo $z, "\n"; $x = 3; $z = ($x ?: 1) + put($x, 4); echo $z, "\n"; $x = 3; $z = (int)$x + put($x, 4); echo $z, "\n";
$x = 3; $z = $x + (put($x, 4) ? $x : 0); echo $z, "\n"; $x = 3; $z = $x + ($x > 1 ? put($x, 9) : 0); echo $z, "\n"; $x = 3; $z = $x + ($x > 5 && put($x, 9)); echo $z, "\n";
$x = 2; $z = $x * ($x + put($x, 5)) * $x; echo $z, "\n"; $x = 2; $z = ($x + $x) * put($x, 5); echo $z, "\n";
$u = 1; $w = &$u; unset($u);
echo $u + lose($q), "\n";
$p = 1; $o = &$p; unset($p);
echo $never + $p, "\n";
echo $p + $never, "\n";
echo $p . $never, "\n"; echo $never . $p, "\n"; echo $p . lose($q) . $never, "\n";
if ($never == $p) echo "eq\n"; if ($p == $never) echo "eq\n";
echo $p[$never], "|\n"; echo $never[$p], "|\n"; echo $p[lose($q)], "|\n";
$a = [1]; $a[$p] = lose($q); foreach ($a as $i => $v) echo "$i=>$v "; echo "\n";
$c = "$p" . lose($q); echo $c, "\n"; $c = "$p$never"; echo $c, "|\n";
function inner() { $s = 1; $t = &$s; $g = [1, 2, 3]; $h = &$g; $z = $s + put($s, 5) * $s; echo $z, ' ', $g[$s - 5] + $g[put($s, 2)] + $g[$s], "\n"; $g[$s] = put($s, 0); echo $g[0], $g[2], "\n"; for ($s = 0; $s < put($e, 3); $s++) echo $s . put($s, $s + 1), ' '; echo "\n"; }
inner(); inner();
// The first variable with no value warns first, each at its line.
function warn_apart() { echo cut_text($b . $d), "|\n"; echo $b . $d . $e . $d, "|\n"; $r = &$d; }
function warn_after() { echo $b . ($q[$d] ?? 'n'), cut_text($b . ($q[$d] ?? 'n')), "\n"; echo $b + ($q[$d] ?? 1), "\n"; $r = &$b; }
function cut_text($v) { return $v; }
function add_nothing() { $a .= 'x'; echo $a, "\n"; $b += 2; $c = [&$a, &$b]; echo $c[1], "\n"; }
warn_apart();
warn_after();
add_nothing();
