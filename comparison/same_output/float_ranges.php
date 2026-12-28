<?php
// range() of whole numbers and floats: ends that a step just misses, just
// reaches or passes by a rounding, up and down, short and long, kept in
// the same variable so that a list is written over the one before it.
function show_range($name, $items) {
    $item_count = count($items);
    echo $name, ' ', $item_count, ': ', $items[0] === (float) $items[0] ? 'float' : 'other';
    foreach ($items as $place => $item) {
        if ($place < 4 || $place > $item_count - 3) {
            echo ' ', $item;
        }
    }
    echo "\n";
}
$steps = [0.5, 0.1, 0.25, 0.3, 0.7, 1.5, 2.5, 1.1, 3.3, 0.05];
foreach ($steps as $step) {
    foreach ([[0, 3], [3, 0], [1, 9], [-4, 4], [7, -7], [100, 103], [5, 9]] as [$first, $last]) {
        if ($step > abs($first - $last)) {
            continue;
        }
        $items = range($first, $last, $step);
        show_range("$first to $last by $step", $items);
        $items = range($first + 0.1, $last + 0.1, $step);
        show_range("$first.1 to $last.1 by $step", $items);
        if ($first > $last) {
            $items = range($first, $last, -$step);
            show_range("$first to $last by -$step", $items);
        }
    }
}
$items = range(-0.0, 1.0, 0.25);
show_range('from -0.0', $items);
$items = range(2.5, 2.5, 0.5);
show_range('the same', $items);
$items = range(2.5, 2.5, -3.7);
show_range('the same, any step', $items);
$items = range(1, 2.0, 0.5);
show_range('a float end', $items);
$items = range(1, 5, 2.0);
show_range('a whole float step', $items);
$items = range(0, 9007199254740993, 4503599627370496.5);
show_range('far apart', $items);
$items = range(PHP_INT_MIN, PHP_INT_MAX, 4611686018427387904.0);
show_range('all there are', $items);
foreach ([['a', 'e', 2], ['e', 'a', 2], ['a', 'c', 2], ['Z', 'a', 3], ['x', 'x', 1], ['A', 'z', 5], ['z', 'y', 1]] as [$first, $last, $step]) {
    $items = range($first, $last);
    show_range("$first to $last", $items);
    $items = range($first, $last, $step);
    show_range("$first to $last by $step", $items);
}
for ($length = 0; $length < 12; $length++) {
    $items = range(5, 5 + $length);
    show_range("whole $length", $items);
    $items = range(5 + $length, 5);
    show_range("whole down $length", $items);
}
