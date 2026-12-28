<?php
// Calls of values whose functions are copied where they are called (epic 19,
// story 5): what the closure holds, what the call may change under way, and
// the values a copied body moves instead of copying.
$n = 5; $total = 0; $list = [1, 2];
$add = function (int $x) use ($n): int { return $x + $n; };
$sum = function ($x) use (&$total) { $total += $x; };
$count = function () { static $c = 0; return ++$c; };
$two = function ($a, $b = 7) { static $x = 1, $y = [1, 2]; $x += $a; return $x . ':' . $b . ':' . $y[1]; };
$arr = function ($k) use ($list) { return $list[$k] ?? 'none'; };
$arrow = fn($x) => $x * $n + $missing;
$ok = fn($x) => $x * $n;
for ($i = 0; $i < 3; $i++) {
    echo $add($i), ' ', $sum($i) ?? 'null', ' ', $count(), ' ', $two($i), ' ', $two($i, 'z'), ' ', $arr($i), ' ', $ok($i), "\n";
    echo $arrow($i), "\n";
}
echo $total, "\n";
$other = $count; echo $other(), $count(), "\n";
$copy = clone_like($count); echo $copy(), $count(), "\n";
function clone_like($f) { return $f; }
// changing the variable from its own arguments
$f = function ($x, $y) use ($n) { return "$x-$y-$n"; };
echo $f($f = 1, 2), "\n"; var_dump_($f);
function var_dump_($v) { echo $v === 1 ? "int 1" : "other", "\n"; }
// the reference changed while the call's values are worked out
$total = 1;
$get = function ($x) use (&$total) { $total = $total * 2; return $total + $x; };
echo $get($total = 10), ' ', $total, "\n";
echo $get($get($get(1))), ' ', $total, "\n";
// unset shares
unset($total); echo $get(1), "\n"; echo isset($total) ? 'set' : 'unset', "\n";
// arrays in references
$items = []; $push = function ($v) use (&$items) { $items[] = $v; return count($items); };
for ($i = 0; $i < 4; $i++) echo $push($i), ','; echo count($items), "\n";
$memo = function ($k) { static $m = []; if (isset($m[$k])) return 'hit' . $m[$k]; $m[$k] = $k * 2; return $m[$k]; };
echo $memo(1), $memo(1), $memo(2), $memo(1), "\n";
// text values
$label = 'L' . $n; $tag = function ($x) use ($label) { return $label . $x; };
for ($i = 0; $i < 3; $i++) { $t = $tag($i); echo $t, ' '; } echo "\n";
// functions as values
function step($v) { return $v + 3; } function scale($v) { return $v * 5; }
$held = step(...); $fs = ['a' => step(...), 'b' => scale(...), 'c' => 'step', 'd' => fn($q) => "<$q>"];
foreach (['a', 'b', 'c', 'd', 'a'] as $k) echo $fs[$k](12), ' ', $held(1), "\n";
function twice(callable $g, $x) { return $g($g($x)); }
echo twice($held, 1), twice('scale', 2), twice($fs['b'], 3), twice(fn($z) => $z - 1, 3), "\n";
foreach ($fs as $k => $g) echo $k, $g(7), ' '; echo "\n";
// currying
$c = fn($a) => fn($b) => $a * 10 + $b; echo $c(1)(2), $c(3)(4), "\n";
$fact = function ($n) use (&$fact) { return $n < 2 ? 1 : $n * $fact($n - 1); }; echo $fact(6), "\n";
// warnings and a handler that takes the closure away
set_error_handler(function ($no, $msg) use (&$add, &$bad) { echo "[$msg]"; $bad = null; return true; });
$tt = 1; $bad = function ($x) use (&$tt) { $tt += $x; $tt += 1; return $tt; };
echo $bad('5 apples'), ' ', $tt, "\n"; echo $bad === null ? 'gone' : 'there', "\n";
$bad = function ($x) use ($n, $label) { return $x + $n . $label; };
echo $bad('6 pears'), "\n"; echo $bad === null ? 'gone' : 'there', "\n";
$und = function ($x) use ($n) { return $x ?? 'nul' . $n; }; echo $und($nothing), "\n";
echo $held(1, 2, 3), "\n";
// a value the body gives as it is, kept for the next call
$word = 'w' . $n; $give = function ($x) use ($word) { return $x === null ? $word : $x . $word; };
echo $give(null), $give(null), $give('a'), $give(null), "\n";
$pick = function ($x) use ($word, $items) { if ($x === 1) { return $word; } if ($x === 2) { return $items; } return null; };
echo $pick(1), count($pick(2)), $pick(3) ?? 'null', $pick(1), count($pick(2)), "\n";
$late = function ($x) use ($word) { $word = $word . $x; return $word; };
echo $late(1), $late(2), ' ', $word, "\n";
// what a call gives a closure
function keep_pair($a, $b) { return function ($x) use ($a, $b) { return $x === null ? $b : $a . $x . $b; }; }
function keep_twice($a) { return function () use ($a) { return $a . $a; }; }
function keep_changed($a) { $a = $a . '!'; return fn() => $a; }
for ($i = 0; $i < 3; $i++) {
    $text = 't' . $i; $made = keep_pair($text, 'e' . $i); $twin = keep_pair($text, $text);
    echo $made(null), $made('-'), $twin('+'), $text, keep_twice('q' . $i)(), keep_changed($text)(), $text, "\n";
}
// `===` of two written values, in every order
$same = fn($x) => $x === null ? 'null' : ($x !== 1 ? 'other' : 'one');
echo $same(null), $same(1), $same('1'), $same(1.0), $same([]), "\n";
// a counter given at once
$down = function () { static $c = 9; return --$c; };
for ($i = 0; $i < 3; $i++) { $left = $down(); echo $left, ' '; $down(); }
echo $down(), "\n";
// functions given to a function that calls them more than once
function apply_both($g, $h, $x) { return $g($h($x)) . $h($g($x)); }
$raise = fn($x) => $x + $n;
foreach ([1, 2, '3'] as $x) { echo apply_both($raise, $held, $x), apply_both('step', $raise, $x), ' '; }
echo "\n";
// a parameter given what a reference, a captured value or a call has
$c = 2.5; $a = 4; $l = ['k' => 'v']; $word = 'w' . $a; $id = fn($z) => $z; $bump = function ($z) use (&$c) { $c = $c . '.'; return $z . $c; };
$q1 = function ($x) use (&$c) { $x = $c; echo $x, ' '; };
$q2 = function ($x) use ($id) { $x = $id($x . 'z'); return $x; };
$q3 = function ($x, $y = 5) use (&$l) { $x = $l; $x['n'] = $y; return $x; };
$q4 = function ($x) use ($bump) { $y = $x; $x = $bump($x); return $x . $y; };
$q5 = function ($x) use ($word) { $x = $word; $x .= '!'; return $x . $word; };
$q6 = function ($x) use (&$word) { $y = $word; $word = $x; $x = $y; return $x; };
for ($i = 0; $i < 3; $i++) { $t = 't' . $i;
    $q1($a - 6); $q1($t); echo $q2($t), $t, $q2($i), ' ', count($q3($l)), count($l), $q3($t, $i)['n'], ' ', $q4($t), $t, ' ', $q5($t), $t, $word, ' ', $q6($t), $t, $word, "\n"; }
$late = function ($x) { static $s = 1; $s = 0; $x = $s; return $x - 1; };
echo $late(5), $late(6), "\n";
// an array a closure took, joined with itself: one warning
$listed = [1]; $twice_joined = function ($x) use ($listed) { $listed .= $listed; return $listed . $x; };
echo $twice_joined(1), $twice_joined(2), "\n";
