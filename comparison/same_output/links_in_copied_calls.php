<?php
// Small functions that change what `$$name` gives them, whose code is
// copied where they are called.
$a = 1; $b = 2; $k = 3; $big = PHP_INT_MAX - 5; $text = '4'; $ra = &$a; $rb = &$b; $rk = &$k; $rg = &$big; $rt = &$text;
function add_a(&$t, $n) { $t += $n; }
function sub_named_a($t, $n) { global $$t; $$t -= $n; }
function mul_a(&$t) { $t *= 2; }
for ($i = 0; $i < 12; $i++) {
  $n = $i % 2 ? 'a' : 'b'; add_a($$n, $i); sub_named_a($n, 3); mul_a($$n);
  add_a($$n, $$n); add_a($$n, $a); add_a($k, $$n);
  $m = $i > 4 ? 'text' : 'k'; add_a($$m, 1); sub_named_a($m, $k);
  $z = $i == 7 ? 'unset_yet' : 'big'; add_a($$z, 1); sub_named_a($z, $i); 
  $c = &$$n; $c += 1; unset($c); $c = 5; $c = &$$n; $c -= 2; unset($c);
  if ($i == 8) { unset($ra); unset($rk); } if ($i == 9) { $a = 1.5; } if ($i == 10) $b = '12';
  echo $a, ' ', $b, ' ', $k, ' ', $big, ' ', $text, ' ', $unset_yet ?? '-', "\n";
  if ($i == 10) $b = 7;
}
function inner_a() { $x = 1; $y = 2; $rx = &$x; $ry = &$y; for ($i = 0; $i < 5; $i++) { $n = $i % 2 ? 'x' : 'y'; add_a($$n, $i); add_a($$n, $x); mul_a($$n); add_a($$n, $missing ?? 2); } echo $x, ' ', $rx, ' ', $y, ' ', $ry, "\n"; }
inner_a(); inner_a();
function add_named_b($name, $n) { global $$name; $$name += $n; }
function add_typed_b(string $name, int $n = 4) { global $$name; $$name .= '-' . $n; return $$name; }
function add_shared_b(&$p, $n) { $p += $n; }
function get_shared_b(&$p, $n = 2) { if ($n > 3) { return $p; } $p = $p . $n; return $n; }
function set_list_b(&$p, $v) { $p = [$v, $v]; }
function two_b(&$p, &$q) { $t = $p; $p = $q; $q = $t; }
function fail_it_b(&$p, $n) { $p = $p + 1; return $p % $n; }
function outer_b($g, $n) { add_named_b($g, $n); add_shared_b($$g, $n); return $$g ?? 'none'; }
$a = 1; $b = 2; $n = 'a'; $name = 'q'; $list = [1, 2]; $p = 5;
add_named_b('a', 1); add_named_b($n, 2); add_named_b($name, 3); add_named_b('name', 4) ;
echo $a, ' ', $q, ' ', $name, "\n";
$name = 'n'; add_named_b('n', '3');
function add_named_c($name, $n) { global $$name; $$name += $n; }
function add_typed_c(string $name, int $n = 4) { global $$name; $$name = $$name . '-' . $n; return $$name; }
function add_shared_c(&$p, $n) { $p += $n; }
function get_shared_c(&$p, $n = 2) { if ($n > 3) { return $p; } $p = $p . $n; return $n; }
function set_list_c(&$p, $v) { $p = [$v, $v]; }
function two_c(&$p, &$q) { $t = $p; $p = $q; $q = $t; }
function outer_c($g, $n) { add_named_c($g, $n); add_shared_c($$g, $n); return $$g ?? 'none'; }
$a = 1; $b = 2; $n = 'a'; $name = 'q'; $list = [1, 2]; $p = 5; $num = 7;
for ($i = 0; $i < 3; $i++) {
  add_named_c('a', 1); add_named_c($n, 2); add_named_c($name, 3); add_named_c('num', $num); add_named_c('i', 0);
  echo $a, ' ', $q, ' ', $name, ' ', $num, "\n";
  $s = 'x'; echo add_typed_c('s'), add_typed_c('s', '7'), add_typed_c($n, 1.0), add_typed_c('name', 3), $s, $name, "\n"; $a = 3;
  add_shared_c($$n, $i); add_shared_c($list[1], $num); add_shared_c($$n, $a); echo get_shared_c($$n), get_shared_c($$n, 5), get_shared_c($list['k'], 1), "\n";
  two_c($$n, $list[0]); two_c($a, $b); echo $a, $b, $list[0], $list['k'], "\n";
  set_list_c($$n, $a); echo $a[0], count($a), "\n"; $a = 1;
  add_shared_c($$n, 1, 2, $i); add_named_c('a', 5, 6); echo $a, "\n";
  echo outer_c('a', 1), outer_c('g', 2), outer_c('n', 0 ), "\n"; $n = 'a';
}
$z = &$$n; $c = $list; $list[0] = 'new'; echo $c[0], $list[0], $z, "\n";

// A parameter by reference that a call leaves out has its default value.
function add_marks(&$first_mark, &$second_mark = 2, $third_mark = 'c', &$fourth_mark = [4])
{
    $second_mark++;
    $first_mark .= 'x';
    $fourth_mark[] = $second_mark;
    return "$first_mark $second_mark $third_mark " . count($fourth_mark) . "\n";
}
function make_mark()
{
    return 5;
}
$given_mark = 1;
$other_mark = 7;
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    echo @add_marks($given_mark, make_mark());
    echo @add_marks(add_marks($given_mark));
    echo add_marks($given_mark), add_marks($given_mark, $other_mark, 'd');
    echo add_marks($given_mark, third_mark: 'e'), $given_mark, $other_mark, "\n";
}

// A copied call that gives the variable on, and one that lets go of it.
function add_total(&$given_total, $given_number)
{
    $given_total += $given_number;
}
function chain_totals(&$given_value)
{
    add_total($given_value, 10);
    return compact('given_value')['given_value'];
}
function drop_value(&$given_value)
{
    unset($given_value);
    $given_value = 'local';
}
echo chain_totals($chained_total), $chained_total, "\n";
drop_value($chained_total);
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    chain_totals($chained_total);
    drop_value($chained_total);
}
echo $chained_total, "\n";

// Beside functions that are called and never declared, a name is still
// compared with those of the function it is in.
function choose_later($later_number)
{
    if ($later_number > 9) {
        never_declared($later_number);
        never_declared_too($later_number);
    }
    return $later_number;
}
function set_by_name($variable_name, $new_value)
{
    global $$variable_name;
    $$variable_name = $new_value;
    return $new_value;
}
function hold_other($held_value, $held_name)
{
    return $held_name . $held_value;
}
$new_value = 'script';
$variable_name = 'own';
foreach (['new_value', 'later_total', 'variable_name', 'held_name', 'new_value'] as $way_number => $loop_name) {
    echo set_by_name($loop_name, choose_later($way_number)), $new_value, $variable_name, "\n";
}
echo hold_other($later_total, $held_name), "\n";
