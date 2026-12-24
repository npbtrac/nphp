<?php
// Strings that take the place of the string an element holds, turn after
// turn: an array written again with a string made for it, and a string
// kept in a variable and stored in an element. Compiled programs write
// these where the old string was (improvement 18.2's eleventh round);
// what the script sees must not change.

function make_pair($number) {
    $pair = ['id' => $number, 'name' => 'n' . $number];
    $pair = ['id' => $number + 1, 'name' => 'm' . $number];
    return $pair['name'] . '/' . $pair['id'];
}

function fill_names($count) {
    $names = [];
    for ($index = 0; $index < $count; $index++) {
        $name = 'name ' . $index % 7;
        $names['k' . $index % 5] = $name;
        $names[$index % 3] = $name;
    }
    return $names['k0'] . $names['k4'] . $names[0] . $names[2] . count($names);
}

// An array written again, with strings made for its places.
$total = 0;
$kept = [];
for ($turn = 0; $turn < 2000; $turn++) {
    $form = array($turn, 'name' => 'n' . $turn, 'long' => 'a long label that takes more than sixty-four bytes of room in its block ' . $turn);
    if ($turn % 500 == 0) {
        $kept[] = $form['name'];
        $kept[] = $form;
    }
    $total += $form[0] + ($form['name'] === 'n' . $turn) + ($form['long'] === 'a long label that takes more than sixty-four bytes of room in its block ' . $turn);
    $mixed = ['a' => 'x' . $turn % 7, 'b' => $turn % 3 ? 'text ' . $turn : [$turn], 'c' => 'y' . $turn % 5];
    $total += ($mixed['a'] === 'x' . $turn % 7) + ($mixed['c'] === 'y' . $turn % 5) + ($mixed['b'] === 'text ' . $turn ? 2 : count($mixed['b']));
    $grown = ['name' => 'g' . $turn % 11, 'size' => $turn];
    $grown['name'] .= '!';
    $total += ($grown['name'] === 'g' . $turn % 11 . '!') + $grown['size'];
    if ($turn % 400 == 0) {
        echo make_pair($turn), "\n";
    }
}
echo $total, "\n";
echo $kept[0], ' ', $kept[1]['name'], ' ', $kept[2], ' ', $kept[3]['long'], ' ', $kept[6], "\n";
echo $form['name'], ' ', $mixed['a'], ' ', $mixed['c'], ' ', $grown['name'], "\n";

// A string kept in a variable and stored in an element.
$items = [];
$total = 0;
$kept_text = '';
$kept_item = '';
for ($turn = 0; $turn < 3000; $turn++) {
    $text = 'label ' . $turn;
    $items['k' . $turn % 50] = $text;
    $total += $items['k' . $turn % 50] === 'label ' . $turn;
    if ($turn % 700 == 0) {
        $kept_text = $text;
        $kept_item = $items['k' . $turn % 50];
    }
    // Longer than a small block, then short again, then long.
    $long = 'a label that does not fit in a block of sixty-four bytes at all, turn ' . $turn;
    $items['long'] = $long;
    $short = 'x' . $turn % 3;
    $items['long'] = $short;
    $total += $items['long'] === 'x' . $turn % 3;
    $items['long'] = $long;
    // A string something else holds too.
    $same = $items['k' . $turn % 50];
    $items['same'] = $same;
    $items['other'] = $same;
    $total += ($items['same'] === $text) + ($items['other'] === $text);
    // The variable changes after it is stored: the element does not.
    $changed = 'c' . $turn % 13;
    $items['changed'] = $changed;
    $changed .= '?';
    $total += ($items['changed'] === 'c' . $turn % 13) + ($changed === 'c' . $turn % 13 . '?');
    // The element changes after: the variable does not.
    $items['twice'] = $changed;
    $items['again'] = $changed;
    $items['twice'] .= '+';
    $total += ($items['again'] === $changed) + ($items['twice'] === $changed . '+');
    // A string written in the script, a number and an empty string.
    $items['fixed'] = 'fixed';
    $items['fixed'] = $text;
    $items['fixed'] = 'fixed';
    $items['number'] = $turn;
    $items['number'] = $text;
    $items['number'] = $turn;
    $empty = '';
    $items['empty'] = $text;
    $items['empty'] = $empty;
    $total += $items['empty'] === '';
}
echo $total, ' ', count($items), ' ', $kept_text, ' ', $kept_item, ' ', $items['k49'], ' ', $items['k0'], ' ', $items['same'], ' ', $items['other'], "\n";
echo $items['long'], ' ', $items['fixed'], ' ', $items['number'], ' [', $items['empty'], '] ', $items['changed'], ' ', $items['twice'], ' ', $items['again'], "\n";
echo fill_names(40), "\n";
$text = 'changed';
echo $items['k49'], ' ', $items['same'], ' ', $text, "\n";

// Strings of every length around the sizes of the small blocks.
$sized = [];
$sizes = '';
for ($turn = 0; $turn < 90; $turn++) {
    $piece = '';
    for ($index = 0; $index < $turn % 45; $index++) {
        $piece .= $index % 10;
    }
    $sized['s'] = $piece;
    $sized[$turn % 4] = $piece;
    $sizes .= $sized['s'] === $piece ? 1 : 0;
    $piece .= 'x';
    $sizes .= $sized[$turn % 4] . 'x' === $piece ? 1 : 0;
}
echo $sizes, "\n", $sized['s'], ' ', $sized[0], ' ', $sized[3], "\n";
