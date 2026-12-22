<?php
// The steps improvement 15.2 made quicker, each with what may change
// what it keeps: variables by name (unset, recursion, eval), light
// frames that read their own values, calls and constants by a
// worked-out name, two additions in one step, and a compare with
// __FILE__ or __DIR__.
// named places: unset, scope changes, recursion
function inner_depth($level) {
    $name = 'local_' . ($level % 2);
    $$name = $level;
    if ($level < 4) { inner_depth($level + 1); }
    echo $$name, ' ', ${'local_' . ($level % 2)}, "\n";
}
inner_depth(0);
for ($i = 0; $i < 6; $i++) {
    $n = 'v_' . ($i % 3);
    $$n = $i;
    if ($i == 3) { unset($v_1); }
    echo $n, '=', isset($$n) ? $$n : 'unset', "\n";
    $m = 'v_' . (($i + 1) % 3);
    echo @$$m, "|", @${'v_' . (($i + 1) % 3)}, "\n";
}
$k = 'i'; $$k = 10; echo $i, "\n";
eval('$v_9 = 99;');
$z = 'v_9'; echo $$z, "\n";
$z2 = 'v_0'; echo $$z2, "\n";
function count_values($first_value) { return func_num_args() + func_get_arg(0) - $first_value; }
function args_minus($a, $b) { return func_get_arg(1) - func_num_args() - $a; }
function read_extra($a) { return func_get_arg(1) - $a; }
function only_count() { return func_num_args(); }
echo count_values(5, 6, 7), "\n";
echo count_values(5), "\n";
echo count_values(5.5, 1), "\n";
echo count_values("7", 1, 2), "\n";
echo count_values(PHP_INT_MAX, 1, 2), "\n";
echo count_values(PHP_INT_MIN, 1), "\n";
echo args_minus(10, 3, 9, 9), "\n";
echo args_minus(PHP_INT_MIN, 3), "\n";
echo read_extra(1, 10), "\n";
echo only_count(), only_count(1), only_count(1, 2, 3, 4), "\n";
$t = 0;
for ($i = 0; $i < 300; $i++) { $t += count_values($i, $i, null, true) + args_minus($i, $i * 2) + only_count($i, $i); }
echo $t, "\n";
$u = 0; echo count_values($u, $undefined_one), "\n";
function deep($n) { return $n <= 0 ? func_num_args() : deep($n - 1, 1, 2) + func_num_args(); }
echo deep(5), "\n";
function add_one($v) { return $v + 1; }
function add_text($v) { return $v . "!"; }
function add_big($v) { return $v + PHP_INT_MAX; }
$fn = 'add_one'; $t = 'add_text'; $b = 'add_big';
$x = 5; echo $fn($x), "\n";
echo call_user_func($fn, 2.5), "\n";
echo $t($x), "\n";
echo $b($x), "\n";
echo call_user_func('ADD_ONE', true), "\n";
echo $fn($undefined_var), "\n";
$s = "str"; echo $t($s), "\n";
$total = 0; for ($i = 0; $i < 50; $i++) { $f = 'add_' . ($i % 2 ? 'one' : 'big'); $total = $total + $f($i); } echo $total, "\n";
$out = '';
for ($i = 0; $i < 30; $i++) {
    $n = $i % 7;
    $name = 'K_' . $n;
    $out .= defined($name) ? 'y' : 'n';
    if ($i == 10) { define('K_3', 'three'); }
    if ($i == 20) { define('K_5', 5.5); }
    if (defined('K_' . $n)) { $v = constant('K_' . $n); $out .= ($v === 'three' ? $v : 'a'); }
    $out .= defined($name) ? constant($name) === 'three' ? 'T' : 'o' : '-';
}
echo $out, "\n";
define('CASE_X', 1);
echo defined('case_x') ? 'y' : 'n', defined('CASE_X') ? 'y' : 'n', "\n";
for ($i = 0; $i < 3; $i++) { $nm = $i ? 'CASE_X' : 'NOPE_' . $i; echo defined($nm) ? constant($nm) : 'x'; }
echo "\n";
for ($i = 8; $i < 12; $i++) { echo defined('K_' . $i) ? 'y' : 'n'; define('K_' . $i, $i); echo constant('K_' . $i); }
echo "\n";
// Two additions of whole numbers into another variable.
$base_number = 40;
for ($i = 0; $i < 3; $i++) { $sum_number = $base_number + 3 - $i; echo $sum_number, ' '; }
$base_number = PHP_INT_MAX - 1;
$sum_number = $base_number + 1 + 1; echo $sum_number, ' ';
$base_number = 2.5;
$sum_number = $base_number + 1 - 4; echo $sum_number, ' ';
$base_number = PHP_INT_MIN;
$sum_number = $base_number - 1 + 2; echo $sum_number, "\n";
// The place of the script compared with a variable.
$place_path = __FILE__;
for ($i = 0; $i < 3; $i++) {
    echo $place_path === __FILE__ ? 'same' : 'other', ' ', __DIR__ !== $place_path ? 'apart' : 'one', "\n";
    $place_path = $i ? __DIR__ : 'elsewhere';
}
