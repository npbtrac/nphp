<?php
// A foreach by reference goes on where it was in a copy of the array it walks
// (Zend/tests/gh11244-005.phpt).
function show($label, $list) { echo $label, ': '; foreach ($list as $k => $v) echo $k, ','; echo "\n"; }
$list = ['a' => 1, 'b' => 2, 'c' => 3, 'd' => 4, 'e' => 5];
foreach ($list as $key => &$value) {
    echo "$key ";
    if ($key === 'a') { unset($list['a']); $copies = [$list, $list, $list]; unset($copies[0]['b']); unset($copies[1]['c']); $copies[2]['z'] = 1; unset($list['c']); }
    if ($key === 'd') { $list = $copies[1]; }
}
echo "\n"; show('list', $list); unset($value);
// back to an earlier copy
$list = [10, 20, 30, 40];
foreach ($list as $key => &$value) {
    echo "$key=>$value ";
    if ($key === 1) { $first = $list; $second = $list; $first[] = 50; $second[] = 60; }
    if ($key === 2 && isset($first)) { $list = $first; unset($first); }
}
echo "\n"; unset($value);
// a copy each turn
$list = range(1, 6);
$kept = [];
foreach ($list as $key => &$value) {
    echo $value, ' ';
    $copy = $list; $copy[] = 100 + $key; $kept[] = $copy;
    if ($key === 3) { $list = $kept[1]; }
    if ($key > 20) break;
}
echo "\n", count($list), "\n"; unset($value);
// two loops over one array, shared in the inner one
$list = [1, 2, 3];
foreach ($list as &$outer) {
    foreach ($list as $key => &$inner) {
        echo "$outer$inner ";
        if ($inner === 2 && $outer === 1) { $held = [$list, $list]; $held[0][] = 7; unset($list[$key]); $held[1][] = 8; }
    }
}
echo "\n"; unset($outer, $inner);
// other array, its own pointer
$list = [1, 2, 3]; $other = [5, 6, 7, 8]; next($other); next($other); $third = $other;
$turns = 0;
foreach ($list as &$value) { echo $value, ' '; if (++$turns == 1) $list = $other; if ($turns > 9) break; }
echo "\n"; unset($value);
$list = [1, 2, 3, 4];
foreach ($list as $key => &$value) { echo $value, ' '; unset($list[$key]); $c1 = $list; $c2 = $list; $c1[] = 1; if (count($c2) == 2 && !isset($done)) { $list[] = 9; $done = 1; } }
echo "\n"; unset($value);
function walk_parameter(&$items) { foreach ($items as $k => &$v) { echo "$k "; $a = [$items, $items]; unset($a[0][$k], $items[$k], $a[1][$k]); } echo "\n"; }
$items = ['x' => 1, 5 => 2, 'y' => 3]; walk_parameter($items); var_dump($items);
