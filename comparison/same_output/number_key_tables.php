<?php
// Tables that have whole numbers as their keys only, which no string is
// looked for in, until a string becomes a key: made by a first key, from
// a list, from a kept block, copied, emptied and filled again.
$key_total = 0;
$text_total = '';
// A first key that is a whole number, then a string.
$check_items = [];
for ($turn_index = 0; $turn_index < 40; $turn_index++) {
    $check_number = $turn_index * 13 % 17;
    $check_items[$check_number + 5] = $turn_index;
    $key_total += isset($check_items['none']) ? 100 : 1;
    $key_total += isset($check_items['none' . $check_number]) ? 100 : 1;
    $key_total += $check_items['none'] ?? 2;
    $key_total += $check_items['k' . $turn_index] ?? 3;
    $key_total += empty($check_items['x']) ? 5 : 1000;
    if ($turn_index == 20) {
        $check_items['none'] = 7;
        $check_items['none3'] = 11;
        $check_items['x'] = 'set';
    }
    if ($turn_index == 30) {
        unset($check_items['none']);
    }
}
echo $key_total, ' ', count($check_items), "\n";
// A list that becomes a table, then gets a string as a key.
$list_items = [1, 2, 3];
$key_total += isset($list_items['a']) ? 100 : 1;
$list_items[10] = 4;
$key_total += isset($list_items['a']) ? 100 : 1;
$key_total += $list_items['a' . 1] ?? 7;
$list_items['a'] = 5;
$list_items['a1'] = 6;
$key_total += isset($list_items['a']) ? 100 : 1;
$key_total += $list_items['a' . 1] ?? 7;
unset($list_items[1]);
$key_total += $list_items['a'] + $list_items[10];
echo $key_total, ' ', count($list_items), "\n";
// A copy keeps what its table knows; each goes its own way after.
$first_items = [7 => 'seven', 9 => 'nine'];
$second_items = $first_items;
$second_items['name'] = 'second';
$text_total .= ($first_items['name'] ?? 'none') . ' ' . ($second_items['name'] ?? 'none') . ' ';
$first_items[11] = 'eleven';
$text_total .= ($first_items['name'] ?? 'none') . ' ' . ($second_items[11] ?? 'none') . "\n";
echo $text_total;
// Tables of one element made and freed, with a number then a string as
// the key, and the other way round.
$text_total = '';
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $made_items = [];
    if ($turn_index % 3 == 0) {
        $made_items[5] = 'five';
    } elseif ($turn_index % 3 == 1) {
        $made_items['5x'] = 'text';
    } else {
        $made_items['name'] = 'name';
    }
    $text_total .= ($made_items[5] ?? '-') . ($made_items['5x'] ?? '-') . ($made_items['name'] ?? '-');
    $text_total .= isset($made_items['na' . 'me']) ? 'y' : 'n';
    if ($turn_index % 4 == 0) {
        $made_items['name'] = 'added';
        $text_total .= $made_items['name'];
    }
    $made_items[$turn_index] = $turn_index;
    $text_total .= ($made_items['name'] ?? '.') . count($made_items) . ' ';
    unset($made_items);
}
echo $text_total, "\n";
// A table that grows past its room, of whole numbers alone and then not.
$grown_items = [];
for ($turn_index = 0; $turn_index < 70; $turn_index++) {
    $grown_items[$turn_index * 3 + 1] = $turn_index;
    $key_total += isset($grown_items['label']) ? 1000 : 1;
    if ($turn_index == 50) {
        $grown_items['label'] = 'here';
    }
    if ($turn_index == 60) {
        unset($grown_items['label']);
    }
    $key_total += isset($grown_items['label' . $turn_index]) ? 1000 : 1;
}
echo $key_total, ' ', count($grown_items), ' ', $grown_items['label'] ?? 'gone', "\n";
// Keys that are whole numbers though written as strings stay numbers.
$number_items = [];
$number_items['12'] = 'twelve';
$number_items['-3'] = 'below';
echo $number_items[12], ' ', $number_items[-3], ' ', isset($number_items['012']) ? 'set' : 'not', ' ';
echo isset($number_items['1' . 2]) ? 'set' : 'not', ' ', $number_items['-' . 3] ?? 'none', "\n";
$number_items['012'] = 'text';
echo $number_items['012'], ' ', $number_items['0' . 12] ?? 'none', ' ', count($number_items), "\n";
