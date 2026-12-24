<?php
// Arguments given by name to a function found by its name, in loops: the
// functions the program declares with those names, one after the other, one
// of eval, one that calls itself, and count() with a name (epic 19): nphp
// must print exactly what PHP 8.5.13 prints, in both modes.
function one_way($a = 1, $b = 2, $c = 3) { return func_num_args() . ":$a $b $c;"; }
function two_way($b, $a = 7 * 2) { $b .= '!'; return "two $b $a;"; }
function other_way($q, $z = 1) { return "other $q $z;"; }
function kept($a, $b = [1]) { $b[] = $a; return count($b) . $b[0]; }
if (rand(1, 1) == 1) { function chosen($a, $b = 'd') { return "ch $a $b;"; } } else { function chosen($b) { return 'no'; } }
$list = [1, 2, 3];
for ($i = 0; $i < 25; $i++) {
  $name = $i % 3 == 0 ? 'One_Way' : ($i % 3 == 1 ? 'two_way' : 'chosen');
  echo $name(b: $i, a: 'x'), $name(b: "s$i", a: $i + 1);
  $other = $i % 2 ? 'one_way' : '\kept';
  echo $other(a: $i), $other(b: $list, a: 5), "\n";
  $third = 'other_way'; echo $third($i, z: 4), $third(z: $i, q: 1.5);
  echo count(value: $list), count(value: [$i, [2, 3]], mode: 1), sizeof(value: [$i]), COUNT(value: [$i, 2]), "\n";
}
function self_named($n, $name) { return $n < 1 ? 'end' : $n . $name(n: $n - 1, name: $name); }
echo self_named(5, 'self_named'), "\n";
$own = 'count'; echo $own(value: [1, 2]), "\n";
eval('function fresh($a, $b = 5) { return "fresh $a $b;"; }');
$name = 'fresh'; echo $name(a: 3), $name(b: 3, a: 1);
echo $name(b: $undefined_one, a: 1), "\n";
