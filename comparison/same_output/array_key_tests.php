<?php
// Epic 21, story 1: whether an array has a key that is joined from a text
// and a number, which nphp looks for without making the string.
function test_joined($n, $a) {
    $name = 'k' . $n;
    $hits = array_key_exists($name, $a) ? 1 : 0;
    $hits += key_exists('k' . $n, $a) ? 1 : 0;
    $long = 'a longer name ' . $n;
    if (array_key_exists($long, $a)) { $hits += 10; } else { $hits += 20; }
    $middle = 'abcd' . $n;
    echo array_key_exists($middle, $a) ? 'yes' : 'no', ' ';
    $not = 'kkk' . $n;
    $hits += !array_key_exists($not, $a) ? 100 : 200;
    $both = 'k' . $n;
    $hits += array_key_exists($both, $a) && $n !== 5 ? 1000 : 0;
    echo $hits, "\n";
    return $hits;
}
$keys = [];
foreach ([0, 5, 9, 10, 42, 99, 100, 123, 999, 1000, 1234, 9999, 10000, 98765, 1234567, -1, -45, 9223372036854775807] as $n) {
    $keys['k' . $n] = $n; $keys['abcd' . $n] = null; $keys['a longer name ' . $n] = [$n]; $keys['kkk' . $n] = 1;
}
$keys[7] = 'seven'; $keys['7k'] = 1;
$total = 0;
foreach ([0, 1, 5, 7, 9, 10, 11, 42, 99, 100, 123, 124, 999, 1000, 1234, 9999, 10000, 98765, 1234567, -1, -45, -46, 9223372036854775807, '42', '042', 1.5, 5.0, null, true, false, 'x', '', PHP_INT_MIN] as $n) {
    $total += test_joined($n, $keys);
}
echo $total, "\n";
test_joined(5, [1, 2, 3]); test_joined(5, []); test_joined(5, [5 => 1, 6 => 2]);
test_joined(5, ['k5' => 1]); unset($keys['k5']); test_joined(5, $keys);
$value = 3; $keys['k5'] = &$value; test_joined(5, $keys);
$number = 5;
$name = 'k' . $number; $number = 6; echo array_key_exists($name, $keys) ? 1 : 0, "\n";
$other = 'k' . $number; echo array_key_exists($other, $keys) ? 1 : 0, $other, "\n";
$third = 'k' . $absent; echo array_key_exists($third, $keys) ? 1 : 0, "\n";
$fourth = 'k' . $number; echo array_key_exists($fourth, $missing ?? []) ? 1 : 0, "\n";
$fifth = '5' . $number; echo array_key_exists($fifth, [56 => 1]) ? 1 : 0, "\n";
$sixth = 'k' . $number; echo $number++ + (array_key_exists($sixth, ['k6' => 1]) ? 1 : 0), "\n";
$list = [1]; $seventh = 'A' . $list; echo array_key_exists($seventh, ['AArray' => 1]) ? 1 : 0, "\n";
$counter = 0;
for ($i = 0; $i < 2000; $i++) { $n = rand(0, 20000); $k = 'k' . $n; $counter += array_key_exists($k, $keys) === in_array($n, [0, 5, 9, 10, 42, 99, 100, 123, 999, 1000, 1234, 9999, 10000]) ? 1 : 0; }
echo $counter, "\n";
$last = 'k' . $number; echo array_key_exists($last, $nothing) ? 1 : 0;

// Lists and tables that hold a reference, or have an element taken out.
function test_shared($n, $s) {
  $a = [1, 2, 3, 4, 5]; $r = &$a[0]; $hits = 0;
  for ($i = 0; $i < 9; $i++) { $k = $i + $n; $hits += array_key_exists($k, $a) ? 1 : 0; $t = $s . $i; $hits += array_key_exists($t, $a) ? 100 : 0; $hits += key_exists($i, $a) ? 10000 : 0; }
  echo $hits, "\n";
  unset($a[1]); $k = 1 + $n; echo array_key_exists($k, $a) ? 'yes' : 'no', array_key_exists($s . $k, $a) ? 'yes' : 'no', "\n";
  $b = ['k1' => 1, 'k2' => 2]; $q = &$b['k1']; foreach (['k1','k2','k3'] as $k) echo array_key_exists($k, $b) ? 1 : 0; echo "\n";
}
test_shared(0, 'k'); test_shared(0, '');
