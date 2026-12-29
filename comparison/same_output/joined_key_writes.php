<?php
// Elements written at a key of a text and a number, `$items['k' . $n] =
// ...`: over one that is there and as a new one, in an array of the
// variable's own, one that another variable has too and one with a
// reference, with every kind of value. comparison/same_output is compared
// with PHP's output in both modes.
function show_items($label, $items)
{
    echo $label, ' ', count($items), ':';
    foreach ($items as $key => $value) {
        echo ' ', $key, '=';
        if ($value === null) {
            echo 'null';
        } elseif ((array) $value === $value) {
            echo '[', count($value), ']';
        } else {
            echo $value;
        }
    }
    echo "\n";
}
set_error_handler(function ($level, $message) {
    echo 'told: ', $message, "\n";
    return true;
});

$items = [];
for ($n = -2; $n < 12; $n++) {
    $items['k' . $n] = $n;
}
show_items('new', $items);
for ($n = -2; $n < 12; $n += 3) {
    $items['k' . $n] = 'text ' . $n;
}
show_items('texts', $items);
for ($n = -2; $n < 12; $n += 2) {
    $items['k' . $n] = [$n, $n];
}
show_items('arrays', $items);
$copied_items = $items;
for ($n = -1; $n < 12; $n += 2) {
    $items['k' . $n] = $n * 1.5;
    $items['k' . $n] = $items['k' . $n];
}
show_items('own', $items);
show_items('copy', $copied_items);

// A reference in the array is written through.
$held_value = 'held';
$items['k3'] = &$held_value;
$held_items = $items;
for ($n = 0; $n < 6; $n++) {
    $items['k' . $n] = 'w' . $n;
}
echo $held_value, ' ', $held_items['k3'], ' ', $held_items['k4'], "\n";
show_items('held', $items);

// The array itself, an element of it, and a value that is not there.
for ($n = 0; $n < 3; $n++) {
    $items['k' . $n] = $items;
    $items['k' . $n] = $items['k' . ($n + 1)];
    $items['k' . $n] = $missing_value;
    $items['k' . ($n + 4)] = $items['none' . $n];
}
show_items('itself', $items);
unset($items['k5'], $items['k6']);
for ($n = 4; $n < 8; $n++) {
    $items['k' . $n] = 'again';
}
show_items('taken out', $items);

// Ends that are no whole number, long keys, and other containers.
foreach ([1.5, 'x', null, true, '7', 123456789012, PHP_INT_MIN] as $end) {
    $items['k' . $end] = 'end';
    $items['k' . $end] = 'ended';
    $items['a longer key ' . $end] = 1;
    $items['a longer key ' . $end] = 2;
    $items['5' . $end] = 'digits';
}
show_items('ends', $items);
$no_items = null;
$number_items = [1, 2, 3];
$text_value = 'text';
for ($n = 0; $n < 3; $n++) {
    $no_items['k' . $n] = $n;
    $number_items['k' . $n] = $n;
    $number_items['k' . $n] = $text_value;
    $number_items['k' . $n] = $number_items['k' . $n] . $n;
}
show_items('made', $no_items);
show_items('numbers', $number_items);
$many_items = [];
for ($n = 0; $n < 300; $n++) {
    $many_items['many' . $n % 100] = $n;
}
echo count($many_items), ' ', $many_items['many0'], ' ', $many_items['many99'], "\n";
