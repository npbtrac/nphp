<?php

// Arrays written over the ones they take the place of: `range` of letters,
// whole numbers and floats over lists of each kind, of each length, used
// once or more, with references and with places taken out; and the ends of
// arrays read into variables that hold something else.

function show_items($items)
{
    foreach ($items as $key => $item) {
        echo $key, '=', $item === null ? 'null' : ($item === (array) $item ? 'array' : $item), ' ';
    }
    $items[] = 'next';
    echo '| ', array_key_last($items), ' ', count($items), "\n";
}

function create_old($kind, $length)
{
    $items = [];
    for ($index = 0; $index < $length; $index++) {
        if ($kind === 0) {
            $items[] = 'long text number ' . $index;
        } elseif ($kind === 1) {
            $items[] = $index * 1.5;
        } elseif ($kind === 2) {
            $items[] = [$index, 'x' . $index];
        } elseif ($kind === 3) {
            $items['k' . $index] = $index;
        } else {
            $items[] = $index;
        }
    }
    if ($kind === 5 && $length > 0) {
        unset($items[$length - 1]);
    }
    return $items;
}

for ($length = 0; $length < 14; $length++) {
    for ($kind = 0; $kind < 6; $kind++) {
        $given = create_old($kind, $length);
        $given = range('c', 'k');
        show_items($given);
        $given = create_old($kind, $length);
        $second = $given;
        $given = range(3, 11);
        show_items($given);
        show_items($second);
        $given = create_old($kind, $length);
        $given = range(5, 1, 0.5);
        show_items($given);
        $given = range('e', 'a');
        $given = range(1, 5);
        $given = range(0.5, 4.5);
        $given = range('a', 'e');
        show_items($given);
    }
}

// References among the values taken over, which stay as they are elsewhere.
for ($turn = 0; $turn < 3; $turn++) {
    $items = ['p', 'q', 'r' . $turn];
    $linked = &$items[1];
    $items = range('x', 'z');
    $linked .= $turn;
    show_items($items);
    echo $linked, "\n";
    unset($linked);
}

// The target among the values.
$letters = range('a', 'd');
for ($turn = 0; $turn < 3; $turn++) {
    $letters = range($letters[1], $letters[3]);
    show_items($letters);
    $letters = array_values($letters);
    $letters = array_keys($letters);
    $letters = range('m', 'p');
}
$first = 'b';
$first = range($first, 'e');
show_items($first);
$first = array_first($first);
echo $first, "\n";

// The ends, into variables of each kind.
$arrays = [
    [],
    [4],
    [4, 5.5],
    ['a', 'long text at the end of a list'],
    [[1], [2, 3]],
    [true, false],
    [7 => 1, 8 => 2],
    ['x' => 1, 'y' => 2],
    ['x' => null],
    [0 => 1, 'y' => 'z'],
    [1 => 'a', 0 => 'b'],
    [-3 => 1],
];
$taken = [1, 2, 3, 4];
unset($taken[0]);
$arrays[] = $taken;
unset($taken[3]);
$arrays[] = $taken;
$tables = ['a' => 1, 'b' => 2, 5 => 3];
unset($tables['a']);
$arrays[] = $tables;
unset($tables[5]);
$arrays[] = $tables;
$number = 3;
$arrays[] = [&$number, 2];
$arrays[] = [2, &$number];
foreach ([1, 'text of the target before', [1, 2], null, 1.5] as $before) {
    foreach ($arrays as $items) {
        $first_value = $before;
        $last_value = $before;
        $first_key = $before;
        $last_key = $before;
        $is_list = $before;
        for ($turn = 0; $turn < 2; $turn++) {
            $first_value = array_first($items);
            $last_value = array_last($items);
            $first_key = array_key_first($items);
            $last_key = array_key_last($items);
            $is_list = array_is_list($items);
        }
        show_items([$first_value, $last_value, $first_key, $last_key, $is_list ? 'list' : 'no list']);
    }
}

// Floats and texts read out of lists at a known place.
$total = 0;
for ($turn = 0; $turn < 4; $turn++) {
    $floats = [1.25 * $turn, -0.0, $turn];
    $texts = ['t' . $turn, 'letters'];
    $total += $floats[0];
    $total += $floats[1];
    $total += $floats[2];
    $read_float = $floats[1];
    $read_text = $texts[0];
    $read_number = $floats[2];
    echo $total, ' ', $read_float, ' ', $read_text, ' ', $read_number, "\n";
}
// Halves are rounded up in the count of a range's values.
foreach ([[0, 1, 0.4], [0, 1, 0.3], [1, 2, 0.25], [0, 10, 3.5], [10, 0, 3.5], [0, 1, 0.6], [0, 0, 5.5], [2, 9, 1.4]] as [$from, $to, $step]) {
    show_items(range($from, $to, $step));
    show_items(range($to, $from, $step));
}
