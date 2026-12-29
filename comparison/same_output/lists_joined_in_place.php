<?php
// array_merge of a list and others back into the list's own variable, and
// lists of another length each time in the same variable: what was there
// before, its copies and what holds it stay right.

function showList(string $label, array $items): void
{
    echo $label, ' ', count($items), ':';
    foreach ($items as $key => $value) {
        echo ' ', $key, '=';
        if ((array) $value === $value) {
            echo '[', count($value), ']';
        } else {
            echo $value ?? 'null';
        }
    }
    echo "\n";
}

// Room is left when a longer list was there before.
function joinBothWays(int $longCount): void
{
    $base = array_fill(0, 5, 'base');
    for ($turn = 0; $turn < 4; $turn++) {
        $joined = range(1, $longCount);
        $joined = array_merge($base, [$turn, 'text ' . $turn]);
        $copy = $joined;
        $joined = array_merge($base, $joined);
        showList('before', $joined);
        showList('copy', $copy);
        $joined = array_merge($joined, [$turn => 'last']);
        showList('after', $joined);
        $joined[] = 'next';
        $joined[$longCount + 3] = 'far';
        showList('grown', $joined);
        $joined = array_slice($base, 1, 2 + $turn % 3);
        $joined = array_merge($joined, $base);
        $joined = array_merge($joined, $base);
        $joined = array_merge([['inner', $turn]], $joined);
        showList('again', $joined);
        echo key($joined), ' ', array_pop($joined), ' ', count($joined), "\n";
    }
}
joinBothWays(20);
joinBothWays(64);
joinBothWays(90);

// The other array is of another kind, or there is nothing in it.
$list = range(1, 30);
$list = [1, 2, 3];
$list = array_slice([1, 2, 3, 4], 0, 3);
$list = array_merge(['name' => 'first', 'n'], $list);
showList('named', $list);
$list = range(1, 30);
$list = array_fill(0, 3, 'x');
$list = array_merge($list, []);
$list = array_merge([], $list);
showList('empty', $list);
$list = array_merge([7 => 'seven', 3 => 'three'], $list);
showList('numbers', $list);
$list = array_merge($list, $list);
showList('twice', $list);

// Something else uses the list, or an element of it.
$list = range(1, 30);
$list = array_fill(0, 4, 'text ' . count($list));
$held = &$list[2];
$list = array_merge(['front'], $list);
$held = 'changed';
showList('reference', $list);
unset($held);
$alias = &$list;
$list = range(1, 30);
$list = array_fill(0, 4, 'text ' . count($list));
$list = array_merge($list, ['a', 'b']);
$list = array_merge(['c'], $list);
showList('alias', $alias);
unset($alias);

// Its pointer goes back to the first element.
$list = range(1, 30);
$list = array_fill(0, 4, 'p');
next($list);
next($list);
$list = array_merge($list, ['q', 'r']);
echo key($list), ' ', current($list), "\n";

// While a loop goes over it.
$list = range(1, 30);
$list = array_fill(0, 3, 'w');
foreach ($list as $place => $item) {
    $list = array_merge(['n' . $place], $list);
    $list = array_merge($list, ['e' . $place]);
    echo $place, $item, count($list), ' ';
}
echo "\n";
showList('walked', $list);

// Lists of another length each time.
$total = 0;
for ($turn = 0; $turn < 200; $turn++) {
    $length = 1 + $turn * 37 % 71;
    $row = array_fill(0, $length, 'v' . $turn);
    $total += count($row) + (int) ($row[$length - 1] === "v" . $turn);
    $row = array_pad([$turn], 1 + $turn % 13, 'pad');
    $total += count($row);
    $row = array_slice(range(0, 80), $turn % 40, $length);
    $total += array_sum($row);
    $rows[$turn % 5] = $row;
    $row = array_values($rows[$turn * 3 % 5] ?? [1, 2]);
    $total += array_sum($row);
    $row = array_reverse($row);
    $row = array_keys($row);
    $row[] = 5;
    $total += array_sum($row) + count(array_chunk($row, 1 + $turn % 9));
}
echo $total, "\n";
showList('row', $row);
