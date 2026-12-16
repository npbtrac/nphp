<?php
// Loops that interpreter mode turns inside one step: empty ones, an `if`
// with an `else`, two tests joined by && or ||, and a `while` that adds to
// two variables. Each kind of value, each limit and each place an answer
// can change in the middle of the loop is here (epic 17, story 4).
function show_value($label, $value) { echo $label, '=', $value, "\n"; }
// Empty loops, up to a number and a variable.
for ($i = 0; $i < 100000; $i++) { } show_value('i', $i);
for ($i = 7; $i < 3; $i++) { } show_value('i', $i);
$limit = 9223372036854775807;
for ($i = 9223372036854775800; $i < $limit; $i++) { } show_value('i', $i);
for ($i = 9223372036854775800; $i < 9223372036854775807; $i++) { } show_value('i', $i);
for ($i = 0; $i < $missing; $i++) { } show_value('i', $i);
for ($i = -3; $i < $missing; $i++) { } show_value('i', $i);
foreach_limit(4.5); foreach_limit('6'); foreach_limit('6.5'); foreach_limit('abc'); foreach_limit(null); foreach_limit(true);
function foreach_limit($limit) {
  for ($i = 0; $i < $limit; $i++) { if ($i > 20) { $limit = 1; } } show_value('i', $i);
  for ($i = 0.5; $i < $limit; $i++) { if ($i > 20) { $limit = 1; } } show_value('i', $i);
  if ($limit != 'abc') { for ($i = -2; $i < $limit; $i++) { } show_value('i', $i); }
}
for ($i = 'x'; $i < 'ab'; $i++) { } show_value('i', $i);
for ($i = '3'; $i < 9; $i++) { } show_value('i', $i);
// An else; what each side adds to passes the greatest number.
function count_else($left, $right, $first, $second) {
  for ($i = 0; $i < 6; $i++) { if ($left == $right) { $first++; } else { $second++; } } echo $first, ' ', $second, ' ';
  for ($i = 0; $i < 6; $i++) { if ($left != $right) { $first += 3; } else { $second -= 2; } } echo $first, ' ', $second, ' ';
  for ($i = 0; $i < 6; $i++) { if ($left < $i) { $first = $i; } else { $second = $left; } } echo $first, ' ', $second, ' ';
  for ($i = 0; $i < 6; $i++) { if ($i >= $right) { $first = $second; } else { $second--; } } echo $first, ' ', $second, ' ';
  for ($i = 0; $i < 6; $i++) { if ($left === $right) { $left = $i; } else { $right = $i; } } echo $left, ' ', $right, ' ', $i, "\n";
}
foreach_pair(1, 1); foreach_pair(1, 2); foreach_pair(2.5, 2.5); foreach_pair(2.5, 3); foreach_pair('abc', 'abd'); foreach_pair('10', '1e1'); foreach_pair('5', 5); foreach_pair(null, 0); foreach_pair(true, 'a'); foreach_pair('a string of more than 22 bytes', 'a string of more than 22 bytez'); foreach_pair('a string of more than 22 bytes', 'a string'); foreach_pair('100000000000000000000000000', '1e26');
function foreach_pair($left, $right) {
  count_else($left, $right, 0, 0); count_else($left, $right, 9223372036854775804, -9223372036854775805); count_else($left, $right, 0.5, 1.5);
}
// The loop's own number and limit, changed by either side.
for ($i = 0; $i < 20; $i++) { if ($i < 5) { $i++; } else { $i += 2; } } show_value('i', $i);
$n = 20; $t = 0; for ($i = 0; $i < $n; $i++) { if ($i < 5) { $n--; } else { $t++; } } show_value('i', $i); show_value('n', $n); show_value('t', $t);
$n = 20; $t = 0; for ($i = 0; $i < $n; $i++) { if ($i < 5) { $t++; } else { $n = $i; } } show_value('i', $i); show_value('n', $n); show_value('t', $t);
// Variables with no value: a warning in each turn, or until they get one.
for ($i = 0; $i < 3; $i++) { if ($none == 1) { $t++; } else { $t += 2; } } show_value('t', $t);
for ($i = 0; $i < 3; $i++) { if ($later == 1) { $t++; } else { $later = $i; } } show_value('t', $t);
for ($i = 0; $i < 3; $i++) { if ($i == 1) { $fresh++; } else { $t++; } } show_value('fresh', $fresh);
for ($i = 0; $i < 3; $i++) { if ($i == 1) { $t = $none; } else { $t++; } } show_value('t', $t);
// Two tests.
function count_twice($a, $b, $c) {
  $t = 0; $u = 1.5; $m = 'm';
  for ($i = 0; $i < 12; $i++) { if ($i > $a && $i < $b) { $t++; } } echo $t, ' ';
  for ($i = 0; $i < 12; $i++) { if ($i < $a || $i > $b) { $t++; } } echo $t, ' ';
  for ($i = 0; $i < 12; $i++) { if ($a == $b && $i != $c) { $t += 2; } } echo $t, ' ';
  for ($i = 0; $i < 12; $i++) { if ($a != $c || $b === $c) { $u++; } } echo $u, ' ';
  for ($i = 0; $i < 12; $i++) { if ($c == 'abc' && $i > 3) { $m = $i; } } echo $m, ' ';
  for ($i = 0; $i < 12; $i++) { if (5 > $i || $c != 'abc') { $m = $c; } } echo $m, ' ';
  for ($i = 0; $i < 12; $i++) { if ($i > 3 && $i < 9) { $t = $t + $i; $u--; } } echo $t, ' ', $u, ' ';
  for ($i = 0; $i < 12; $i++) { if ($i > $a and $i < $b) { $t++; } else { $u++; } } echo $t, ' ', $u, ' ';
  for ($i = 0; $i < 12; $i++) { if ($i > $a || $i < $b) { echo $i; } $t--; } echo ' ', $t, ' ';
  if ($a < $b && $b < $c) { echo 'up '; } if ($a > $b || $b > $c) { echo 'down '; } echo $a <= $b && $b >= $c ? 'y' : 'n', "\n";
}
count_twice(3, 8, 5); count_twice(3, 3, 'abc'); count_twice(2.5, 7.5, 2.5); count_twice('4', '9', 9); count_twice('abc', 'abc', 'abc'); count_twice(null, true, null); count_twice('a string of more than 22 bytes', 'a string of more than 22 bytes', 'x'); count_twice(8, 3, -1);
$t = 0; for ($i = 0; $i < 3; $i++) { if ($i > 0 && $i < $none) { $t++; } } show_value('t', $t);
for ($i = 0; $i < 3; $i++) { if ($none > 0 || $i < 2) { $t++; } } show_value('t', $t);
for ($i = 0; $i < 3; $i++) { if ($i > 0 || $none < 2) { $t++; } } show_value('t', $t);
// While loops that add to two variables, in either order.
function count_while($word, $total, $i, $limit) {
  while ($i < $limit) { if ($word == 'abd') { $total++; } $i++; $total = $total + 1; } echo $total, ' ', $i, ' ';
  $i = 0; while ($i < 9) { if ($word != 'abd') { $total += 5; } $total--; $i += 2; } echo $total, ' ', $i, ' ';
  $i = 0; while ($i < 9) { $total -= 7; $i++; } echo $total, ' ', $i, ' ';
  $i = 0; while ($i < 9) { $i++; $i++; } echo $total, ' ', $i, ' ';
  $i = 5; $n = 0; while ($n < 9) { $i++; $n++; } echo $n, ' ', $i, ' ';
  $n = 9; $i = 0; while ($i < $n) { if ($word == 'abc') { $total++; } $n--; $i++; } echo $n, ' ', $i, ' ', $total, ' ';
  $i = 0; while ($i < 9) { if ($i > 3) { $word = $i; } $i = $i + 3; $i = $i - 1; } echo $i, ' ', $word, "\n";
}
count_while('abc', 0, 0, 10); count_while('abd', 0.5, 0, 10); count_while('abd', 9223372036854775800, 0, 10); count_while(4, 9223372036854775805, 0, 4.5); count_while('abc', -9223372036854775800, 0, '7'); count_while('abc', '12', '2', 6); count_while(null, null, null, 3); count_while('abd', 1, 0.5, 5);
$i = 9223372036854775800; $t = 0; while ($i < $limit) { if ($t != 3) { $t++; } $i++; $t += 0; } show_value('i', $i); show_value('t', $t);
$i = 9223372036854775800; $t = 0; while ($i < $limit) { if ($t != 3) { $t++; } $t++; $i += 4; } show_value('i', $i); show_value('t', $t);
$i = 0; while ($i < 4) { if ($i == 2) { $new++; } $i++; $total++; } show_value('new', $new); show_value('total', $total);
// A type that changes while a loop turns: the answer does too.
$v = 'abc'; $w = 5; $t = 0; for ($i = 0; $i < 6; $i++) { if ($v == 'abc') { $v = $w; } else { $t++; } } show_value('v', $v); show_value('t', $t);
$v = 1; $w = 'abc'; $t = 0; for ($i = 0; $i < 6; $i++) { if ($v != $w) { $v = $w; } else { $t++; } } show_value('v', $v); show_value('t', $t);
$v = 9223372036854775806; $t = 0; for ($i = 0; $i < 6; $i++) { if ($v > 5) { $v++; } else { $t++; } } show_value('v', $v); show_value('t', $t);
$nan = 9.0e307 * 10 - 9.0e307 * 10; $t = 0; $u = 0; for ($i = 0; $i < 6; $i++) { if ($nan == $nan) { $t++; } else { $u++; } } show_value('t', $t); show_value('u', $u);
for ($i = 0; $i < 6; $i++) { if ($nan != $nan) { $t++; } else { $u++; } } show_value('t', $t); for ($i = 0; $i < 6; $i++) { if ($nan >= 1.5) { $t++; } else { $u++; } } show_value('u', $u);
