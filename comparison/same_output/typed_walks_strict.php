<?php
// A walk in a file with strict_types: its keys and values are checked as
// any other value, and next() and the others give what the array has.
declare(strict_types=1);

function to_float(float $number): float
{
    return $number;
}
function sum_of(array $items, float $total = 0): float
{
    foreach ($items as $key => $item) {
        $total += to_float($item) + to_float($key);
    }
    return $total;
}
function moved(iterable $items): ?int
{
    next($items);
    return current($items) === false ? null : current($items);
}
function first_key(array $items): string
{
    foreach ($items as $key => $item) {
        return $key;
    }
    return 'none';
}

for ($turn = 0; $turn < 3; $turn++) {
    echo sum_of([1, 2.5, 3]), ' ', moved([4, 5]), ' ', moved([4]) ?? 'null', ' ';
    echo first_key(['a' => 1]), ' ', first_key([]), "\n";
}
foreach ([['a' => 1], [7 => 1]] as $items) {
    echo first_key($items), "\n";
}
