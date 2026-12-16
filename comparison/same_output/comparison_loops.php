<?php
// Loops that end in an `if` which compares two variables, or a variable and
// a string: nphp runs such a loop in one step, so each kind of value, each
// limit and each thing the `if` can do is here (epic 17, story 4). Then
// strings of every length, and strings of digits too long for a whole number.
function show_value($label, $value) { echo $label, '=', $value, "\n"; }
// The limit is in a variable, and is the greatest number there is.
$limit = 9223372036854775807; $largest = 0; $turns = 0;
for ($i = 9223372036854775803; $i < $limit; $i++) { if ($i > $largest) { $largest = $i; } $turns++; }
show_value('max', $i); show_value('largest', $largest); show_value('turns', $turns);
for ($i = 9223372036854775803; $i < $limit; $i++) { if ($i > $largest) { $largest = $i; } }
show_value('max', $i); show_value('largest', $largest);
for ($i = 9223372036854775803; $i < 9223372036854775807; $i++) { if ($i == $largest) { $turns++; } }
show_value('max', $i); show_value('turns', $turns);
for ($i = 5; $i < -9223372036854775807 - 1; $i++) { if ($i == $largest) { $turns++; } } show_value('i', $i);
// What the if adds to passes the greatest number, or is the loop's own.
$count = 9223372036854775805; $a = 1; $b = 1;
for ($i = 0; $i < 5; $i++) { if ($a == $b) { $count++; } } echo $count, "\n";
for ($i = 0; $i < 9; $i++) { if ($a == $b) { $i++; } } show_value('i', $i);
for ($i = 0; $i < 9; $i++) { if ($i > $a) { $i = $a; $a = 20; } } show_value('i', $i);
$n = 9; for ($i = 0; $i < $n; $i++) { if ($i > $a) { $n = $i; } } show_value('i', $i); show_value('n', $n);
$n = 9; $a = 3; for ($i = 0; $i < $n; $i++) { if ($i > $a) { $n = $i; } } show_value('i', $i); show_value('n', $n);
$n = 9; $a = 3; for ($i = 0; $i < $n; $i++) { if ($i > $a) { $a = $i; } } show_value('a', $a);
for ($i = 0; $i < $i; $i++) { if ($i > $a) { $a = $i; } } show_value('i', $i);
// Other types: in the test, the copy, the loop's number and its limit.
count_turns(2.5, '7', 7); count_turns('3', 3, 6.5); count_turns('abc', 'abd', '4'); count_turns(null, '', '3 '); count_turns(true, 'x', 5); count_turns('1e1', '10', 4); count_turns('0x1', '', 3);
function count_turns($left, $right, $limit) {
  $equal = 0; $same = 0; $other = 'none'; $less = 0; $step = 1.5; $word = 'w';
  for ($i = 0; $i < $limit; $i++) { if ($left == $right) { $equal++; } } 
  for ($i = 0; $i < $limit; $i++) { if ($left === $right) { $same++; } }
  for ($i = 0; $i < $limit; $i++) { if ($left != $right) { $other = $left; } }
  for ($i = 0; $i < $limit; $i++) { if ($left < $right) { $less++; } }
  for ($i = 0; $i < 4; $i++) { if ($left <= $right) { $step++; } }
  for ($i = 0; $i < 4; $i++) { if ($left !== $right) { $word++; } }
  for ($j = 0.5; $j < $limit; $j++) { if ($left > $right) { $less++; } }
  echo $equal, ' ', $same, ' ', $other, ' ', $less, ' ', $step, ' ', $word, ' ', $i, ' ', $j, "\n";
  for ($i = 0; $i < 4; $i++) { if ($left == 'abc') { $equal++; } }
  for ($i = 0; $i < 4; $i++) { if ($left != '10') { $equal++; } }
  for ($i = 0; $i < 4; $i++) { if ($left === '3') { $other = $right; } }
  for ($i = 0; $i < 4; $i++) { if ('b' > $left) { $equal++; } }
  for ($i = 0; $i < 4; $i++) { if ($left >= '1e1') { $equal++; } }
  echo $equal, ' ', $other, "\n";
}
// Values that change type while the loop turns; warnings in each turn.
$v = 1; $w = 4; for ($i = 0; $i < 6; $i++) { if ($v == $w) { $v = 'four'; } else { $v++; } } show_value('v', $v);
for ($i = 0; $i < 3; $i++) { if ($missing == $w) { $v++; } }
for ($i = 0; $i < 3; $i++) { if ($w != $missing) { $v = $missing; } } show_value('v', $v);
for ($i = 0; $i < 3; $i++) { if ($w != 'x') { $v = $missing; } }
for ($i = 0; $i < $missing; $i++) { if ($w == $v) { $v++; } } show_value('i', $i);
for ($i = 0; $i < 3; $i++) { if ($w == $never) { $v++; } }
for ($i = 0; $i < 6; $i++) { if ($i == $w) { $v = 1; } elseif ($w > $i) { $v = 2; } else { echo $i; } } echo "\n";
// Strings of each length: equal, and different in each place.
$base = 'abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz'; $text = ''; $sum = 0;
for ($i = 0; $i < 45; $i++) { $text .= 'k'; $copy = '';  for ($j = 0; $j < $i; $j++) { $copy .= 'k'; } $same = $copy . 'k'; $last = $copy . 'l'; $first = 'l' . $copy; $nul = $text . '	';
 if ($text == $same) { $sum++; } if ($text === $same) { $sum++; } if ($text == $last) { $sum += 100; } if ($text === $first) { $sum += 100; } if ($text < $last) { $sum++; } if ($text >= $first) { $sum += 1000; } if ($text == $nul) { $sum += 1000; } if ($text < $nul) { $sum++; } if ($nul > $text) { $sum++; } if ($copy < $text) { $sum++; } if ($nul === $text) { $sum += 5000; } }
show_value('sum', $sum);
$digits = ''; $sum = 0; for ($i = 0; $i < 25; $i++) { $digits .= '9'; $zeros = '0' . $digits; $point = $digits . '.0'; $space = $digits . ' '; $letter = $digits . 'a'; if ($digits == $zeros) { $sum++; } if ($digits == $point) { $sum++; } if ($digits == $space) { $sum++; } if ($digits == $letter) { $sum += 100; } if ($digits < $letter) { $sum++; } if ($zeros >= $digits) { $sum++; } } show_value('sum', $sum);
function show_order($a,$b){ echo $a,' ',$b,' ', ($a==$b?"true":"false"),' ', $a<=>$b,"\n"; }
$n='99999999999999999999'; // 20
show_order($n, $n.'.0'); show_order($n.'.0', $n.'.00'); show_order($n, '1e20'); show_order('100000000000000000000','1e20'); show_order('100000000000000000000','1.0e20'); show_order('100000000000000000000.0','1e20'); show_order('100000000000000000000e0','1e20'); show_order('100000000000000000000e0','100000000000000000000.0');t('100000000000000000000e0','100000000000000000000');
show_order('1.00000000000000000000000','1.0000000000000000000000000'); show_order('1.0000000000000000000','1.000000000000000000'); show_order('1.0000000000000000000000000','1'); show_order('1.0000000000000000000000000','1.0');
show_order('0.00000000000000000000000001','0.000000000000000000000000010'); show_order('0.10000000000000000000000001','0.100000000000000000000000010');
show_order('12345678901234567.12345','12345678901234567.123450'); show_order('12345678901234567.12','12345678901234567.120');t('1234567890.1234567890','1234567890.12345678900');
show_order('1.00000000000000000000000e0','1.0000000000000000000000000'); show_order('-100000000000000000000.0','-1e20'); show_order('-100000000000000000000.0','-100000000000000000000'); show_order('-100000000000000000000.0','-100000000000000000000.00');
show_order('9999999999999999999','9999999999999999999.0'); show_order('9999999999999999999.0','9999999999999999999.00'); show_order('9999999999999999999.','09999999999999999999.'); show_order('99999999999999999999.','099999999999999999999.');
show_order('5','99999999999999999999.0'); show_order('9223372036854775807','9223372036854775808.0'); show_order('9223372036854775807','9223372036854775808'); show_order('9223372036854775807','009223372036854775808.00');t('9223372036854775807','09223372036854775807.000');t('0000000000000000000000001','1.0'); show_order('000000000000000000000000.5','0.5'); show_order('9223372036854775807','92233720368547758070e-1'); show_order('9223372036854775807','92233720368547758070.0e-1');t(' 100000000000000000000.0','100000000000000000000.00 ');
