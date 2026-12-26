<?php
function show($label, $list) { echo $label, ':'; foreach ($list as $key => $value) { echo ' ', $key, '=', $value; } echo "\n"; }
function add_one(&$number) { $number = $number + 1; }
$first = 1; $second = &$first; $name = 'second';
echo $$name, "\n"; $$name = 5; echo $first, ' ', $second, "\n";
$$name .= 'x'; echo $first, "\n"; ${'fir' . 'st'} = 7; echo $second, "\n";
unset($$name); echo $first, isset($second) ? 'set' : 'gone', "\n";
$second = 3; echo $first, "\n";
$counted = 4; add_one($counted); $name = 'counted'; echo $$name, "\n"; $$name++; echo $counted, "\n";
function use_names($name, $value) {
    $one = 1; $two = &$one; $three = 9;
    $$name = $value; echo $one, ' ', $two, "\n";
    show('compact', compact('one', 'two', 'three'));
    $names = ['one', 'two']; show('known', compact($names, 'three'));
    show('vars', get_defined_vars());
    extract(['two' => 'from extract', 'four' => 4]); echo $one, ' ', $four, "\n";
    $kept = get_defined_vars(); $one = 'after'; echo $kept['two'], ' ', $kept['three'], "\n";
    $copy = compact('one', 'missing'); $one = 'later'; echo $copy['one'], "\n";
    unset($$name); echo $one, "\n";
    show('again', compact('one', 'two'));
}
use_names('two', 'given'); use_names('one', 'other');
function read_outside() {
    echo $GLOBALS['first'], "\n"; $GLOBALS['third'] = 'by globals';
    $key = 'fourth'; $GLOBALS[$key] = 'by key'; echo $GLOBALS[$key], "\n";
    $GLOBALS['third'] .= '!'; unset($GLOBALS['fifth']);
}
$third = 1; $fourth = &$third; $fifth = &$third; read_outside(); echo $third, ' ', $fourth, ' ', isset($fifth) ? 'set' : 'gone', "\n";
$row = 1; $list_name = 'list'; $list = [1, 2]; $other = &$list; ${$list_name}[] = 3; echo count($other), "\n"; $$list_name = [9]; echo $other[0], "\n";
for ($turn = 0; $turn < 5; $turn++) { ${'item' . $turn} = $turn; } $linked = &$item2; for ($turn = 0; $turn < 5; $turn++) { ${'item' . $turn} += 10; } echo $linked, "\n"; for ($turn = 0; $turn < 5; $turn++) { echo ${'item' . $turn}, ' '; } echo "\n";
foreach (['first', 'third', 'linked'] as $each) { echo $$each, ' '; $$each = $each; } echo $first, $fourth, $item2, "\n";
echo isset($$each) ? 'yes' : 'no', $$each ?? 'none', "\n";
function many_calls($count) { $total = 0; $sum = &$total; for ($i = 0; $i < $count; $i++) { $n = 'sum'; $$n += $i; $x = compact('total', 'sum'); $total = $x['sum']; } return $total; }
echo many_calls(1000), "\n";
