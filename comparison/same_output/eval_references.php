<?php
// References, `global` and `static` in code from `eval`, and variables it
// shares a reference with: at the top of the file, in functions and in
// `eval` itself.
$x = 1; $y = 2;
eval('$z = &$x; $z = 5;'); echo $x, $z, "\n";
$z = 7; echo $x, "\n";
eval('$x++; echo $z;'); echo $x, $z, "\n";
$r = &$y;
eval('$y .= "t";'); echo $r, "\n";
eval('unset($r); $r = 9;'); echo $r, $y, "\n";
function link_one() { global $x; $x .= 'g'; eval('global $y; $y .= "h"; $q = &$x; $q .= "i";'); echo $x, $y, $q, "\n"; return 1; }
link_one(); echo $x, $y, "\n";
eval('function add_all() { global $x, $new; static $n = 5, $l = [1]; $x = $n++; $l[] = $n; $new = count_it($l); echo $n, ";"; }');
function count_it($l) { $c = 0; foreach ($l as $v) { $c += $v; } return $c; }
add_all(); add_all(); add_all(); echo $x, $new, "\n";
for ($i = 0; $i < 3; $i++) { eval('static $s = 1; $s++; echo $s; for ($j = 0; $j < 3; $j++) { static $t = 0; $t++; echo $t; }'); echo $s; }
echo "\n";
$list = [1, 2, 3];
eval('foreach ($list as &$item) { $item *= 2; }'); echo $list[0], $list[2], $item, "\n";
$item = 'e'; echo $list[2], "\n";
foreach ($list as $item) {} echo $list[0], $list[1], $list[2], "\n";
function f($a) {
    $b = &$a; eval('$b = 4; $c = &$b;'); $c .= 'x'; echo $a, $b, $c, "\n";
    static $n = 0; eval('$n++;'); echo $n, "\n";
    $k = 'dyn'; eval('$$k = 3; $w = &$$k;'); $w = 8; echo $dyn, "\n";
    eval('$GLOBALS["made"] = &$a;'); $a = 'late'; return $b;
}
f(1); f(2); echo $made, "\n"; $made = 'now'; echo $made, "\n";
$arr = ['p' => 1];
eval('$e = &$arr["p"]; $e = 2; $arr2 = $arr; $e = 3;'); echo $arr['p'], $arr2['p'], "\n";
eval('$fn = function () use (&$arr) { static $c = 0; $c++; $arr["p"] += $c; };'); $fn(); $fn(); echo $arr['p'], $e, "\n";
for ($i = 0; $i < 4; $i++) { $total = ($total ?? 0) + $i; if ($i == 1) eval('$tt = &$total;'); if ($i == 2) { $tt = 100; } }
echo $total, $tt, "\n";
eval('for ($i = 0; $i < 4; $i++) { $total += $i; if ($i == 1) { eval(\'$uu = &$total;\'); } if ($i == 2) { $uu = 50; } } echo $total;');
function deep() { global $total; $total = 'deep'; }
eval('$local = &$total; deep(); echo $local, $total;');
eval('function made() { $GLOBALS["total"] = 1; $g = &$GLOBALS["total"]; $g = 77; global $brand; $brand .= "b"; } made(); echo $local, $total, $brand;');
made(); echo $brand, "\n"; vars();
function vars() { foreach (get_defined_vars() as $k => $v) echo $k; foreach ($GLOBALS as $k => $v) if ($k[0] == "\0") echo 'hidden'; }
eval('static $once = 3; echo $once;'); echo "\n";
unset($total); echo $local ?? 'none', "\n"; echo isset($total) ? 'set' : 'unset', "\n";

// The text of an eval is worked out before its code links the variables it
// reads, and the variable it goes in is written after.
function mix_loop_values($turn_limit)
{
    $first_mixed = 1;
    $second_mixed = 2;
    $mixed_answer = 0;
    for ($i = 0; $i < $turn_limit; $i++) {
        $mixed_answer = eval('$first_mixed = &$second_mixed; $first_mixed = ' . $first_mixed . ' + ' . $second_mixed . '; return ' . $mixed_answer . ' + ' . $i . ';');
        $second_mixed++;
        echo $first_mixed, ' ', $second_mixed, ' ', $mixed_answer, "\n";
        $first_mixed = eval('unset($first_mixed); $first_mixed = ' . $first_mixed . '; return ' . $second_mixed . ' * 2;');
        echo $first_mixed, ' ', $second_mixed, "\n";
        $mixed_answer = eval('$second_mixed = &$mixed_answer; return ' . $second_mixed . ';') + $mixed_answer;
        $second_mixed += $i;
        echo $first_mixed, ' ', $second_mixed, ' ', $mixed_answer, "\n";
        eval('$mixed_answer = &$link_' . $i . '; $mixed_answer = ' . $second_mixed . ' + eval(\'$first_mixed = &$mixed_answer; return ' . $i . ';\');');
        $first_mixed += 3;
        echo $first_mixed, ' ', $second_mixed, ' ', $mixed_answer, "\n";
    }
}
mix_loop_values(4);
$first_mixed = 5;
$second_mixed = 6;
for ($i = 0; $i < 3; $i++) {
    $first_mixed = eval('$GLOBALS[\'first_mixed\'] = &$second_mixed; return ' . $first_mixed . ' + ' . $second_mixed . ';');
    $second_mixed = $second_mixed + 1;
    echo $first_mixed, ' ', $second_mixed, "\n";
}
