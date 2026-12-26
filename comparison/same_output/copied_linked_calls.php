<?php
// Small functions that work on `global` and `static` variables, called
// in the script's own scope, where nphp copies their steps, and those of
// the small functions they call: what they give, what an error handler
// finds in the variable while it changes, and the calls of a stack trace.
set_error_handler('handle_it');
function handle_it($l, $m, $f, $n) { echo "[$m $n] ", $GLOBALS['total'] ?? 'none', "\n"; return $l !== 8192; }
$total = 13;
$list = [1, 2];
$kind = rand(2, 2);
function pass_total($n) { global $total; add_into($total, $n); }
function add_into(&$t, $n) { $t += $n; }
function step_total() { global $total; step_it($total); }
function step_it(&$t) { $t++; }
function keep_count($n) { static $kept = 10; add_into($kept, $n); return $kept; }
function keep_worked($n) { static $kept = make_four(); $kept += $n; return $kept; }
function keep_deep($n) { static $kept = start_deep(3); $kept += $n; return $kept; }
function start_deep($n) { echo "start $n\n"; return $n > 0 ? start_deep($n - 1) + 1 : 100; }
function two_uses($a, $b) { return inner_sum($a, $b) * inner_sum($b, $a); }
function inner_sum($x, $y) { return $x + $y; }
function show_words($a) { return join_words($a, 7) . "x"; }
function join_words($p, $q) { return $p . "/" . $missing . $q; }
function typed_outer($a) { return typed_inner($a) + 1; }
function typed_inner(int $x): int { return $x * 2; }
function drop_total() { global $total; unset($GLOBALS['total']); add_into($total, 2); }
function text_total($t) { global $total; $total .= $t; }
function make_four() { return 4; }
function show_one($v) { echo $v === null ? 'null' : ($v === true ? 'true' : ($v === '94' ? "'94'" : $v)); }
for ($i = 0; $i < 3; $i++) {
    pass_total($i); step_total();
    echo $total, ' ', keep_count($i), ' ', keep_worked($i), ' ', keep_deep($i), ' ', two_uses($i, 2), ' ', typed_outer($i), "\n";
}
pass_total("6 pears"); echo $total, "\n";
pass_total(1.5); echo $total, "\n";
pass_total(true); pass_total(null); echo $total, "\n";
keep_count("2 x"); echo keep_count(0), "\n";
echo show_words("abc"), "\n";
$total = "9";
pass_total("4"); show_one($total); echo "\n";
$total = "az"; step_total(); echo $total, "\n";
$total = null; pass_total(3); echo $total, "\n";
drop_total(); show_one($total ?? 'gone'); echo "\n";
unset($total); pass_total(5); echo $total, "\n";
unset($total); step_total(); show_one($total); echo "\n";
text_total("ab"); text_total([]); echo $total, "\n";
$total = 1; $total %= "7 x"; echo $total, "\n";
$total = 5; $total = $total * "2 x"; echo $total, "\n";
$total = $list; $total += [5, 6, 7]; echo $total[2], "\n";
$total = 9223372036854775807; pass_total(1); show_one($total); echo "\n";
function read_kept($d) { static $c = 5; $a = ($d = ($c ?? 1)); return $d; }
echo read_kept(7), read_kept(null), "\n";
function add_words($n) { $GLOBALS['total'] += $n; }
$total = 19;
for ($i = 0; $i < 2; $i++) { pass_total("$i y"); add_words("$i z"); }
$total += "2 w"; echo $total, "\n";
$count = 18;
foreach ([1, 2] as $w) { $total = $count; unset($count); }
function share_total() { global $total, $count; $total = $count; }
$total = 4; share_total(); show_one($total); echo "\n";
$text = "Zz"; $old = $text++; echo $old, $text, "\n";
$text = "a!"; $text = $text--; echo $text, "\n";
echo two_uses([], 5);
