<?php
// Calls whose function's body is copied where they are, with a default
// value that is worked out, func_num_args() and arrays the body changes
// (epic 19): nphp must print exactly what PHP 8.5.13 prints, in both modes.
const LIST_ITEMS = [3, 4];
function add_worked($a, $b = LIST_ITEMS[1] * 2) { return $a + $b; }
function fill_list($a, $l = [1, 2]) { $l[] = $a; $l[0] = 9; return $l; }
function change_paths($a, $l = [1, 2]) { $l['k']['z'] = $a; $l[1] += 5; unset($l[0]); return count($l) . $l[1] . $l['k']['z']; }
function count_given($a = 1, $b = 2, $c = 3) { return func_num_args() + $a + $b + $c; }
function read_last($l, $x = 1.5) { $l[] = $x; return $l[count($l) - 1]; }
function join_worked($a, $s = 'n' . 1) { $s .= $a; return "$s-$a"; }
function fill_either($a, $l = []) { if ($a > 1) { $l[] = $a; return $l; } $l['q'] = 1; return $l; }
function fill_given($l) { $l[3] = 1; }
function choose_worked($a, $b = null ?? 7) { return $a . $b; }
function warn_once($a, $b = 1 + LIST_ITEMS[7]) { return $a . $b; }
$keep = [5, 6];
for ($i = 0; $i < 3; $i++) {
    echo add_worked($i), add_worked($i, 5), add_worked(b: 3, a: $i), "\n";
    show_list(fill_list($i)); show_list(fill_list(7)); show_list(fill_list($i, $keep));
    echo change_paths($i), change_paths(8), count_given(), count_given($i), count_given(5, 6), count_given(b: 5), count_given(c: 9), count_given(1, 2, 3, 4), "\n";
    echo read_last($keep), read_last($keep, 'z'), read_last([1], 7), count($keep), join_worked($i), join_worked(4), join_worked(4, 'q'), "\n";
    show_list(fill_either($i)); show_list(fill_either(5)); fill_given($keep); echo count($keep), choose_worked($i), choose_worked(1, 2), "\n";
    echo warn_once($i), warn_once('p'), "\n";
}
function show_list($l) { show_items($l, 0); echo "\n"; }
function show_items($l, $n) { for ($k = 0; $k < 5; $k++) { echo $l[$k] ?? '-', ','; } echo $l['q'] ?? '', count($l); }
const Q = 3;
function grow_both($n, $by = Q - 1) { $n += $by; $by++; return $n * $by; }
function call_itself($n, $d = Q * 2) { return $n < 1 ? $d : call_itself($n - 1); }
function read_missing($a, $l = [Q]) { $l[0] = $zz; $l[$a] = $yy; return $l[$a]; }
$t = 0;
for ($i = 0; $i < 50; $i++) { $t += grow_both($i); $t += grow_both($i, $i); $t += call_itself($i % 4); }
echo $t, "\n"; echo read_missing(4) ?? 'nul', "\n";

// A default value whose constant comes later, one that is a string or an
// array each time, and the function's own block beside its copies.
function read_late($some_text, $late_value = LATE_VALUE . '!', $late_list = [LATE_VALUE]) {
    $late_list[] = $some_text;
    return $late_value . count($late_list) . $late_list[0];
}
define('LATE_VALUE', rand(3, 3) . 'late');
$own_name = 'read_late';
for ($i = 0; $i < 12; $i++) {
    echo read_late($i), $own_name($i), read_late($i, 'given'), add_worked($i), "\n";
    $own_name = $i % 2 ? 'read_late' : 'READ_late';
}
$later_name = 'add_worked';
echo $later_name(1), $later_name(1, 2), "\n";
