<?php
// Keys looked for in arrays that have nothing: never filled, emptied by
// unset (the array keeps its form and its room), and filled again.
$check_items = [];
$seen_text = '';
for ($turn_index = 0; $turn_index < 8; $turn_index++) {
    $check_number = $turn_index * 7 + 3;
    $seen_text .= isset($check_items[$check_number]) ? 'a' : 'b';
    $seen_text .= isset($check_items['none' . $check_number]) ? 'c' : 'd';
    $seen_text .= $check_items['none'] ?? 'e';
    $seen_text .= empty($check_items[$check_number]) ? 'f' : 'g';
    $check_items[$check_number] = $check_number;
    $check_items['none' . $check_number] = 'h';
    $seen_text .= isset($check_items[$check_number]) ? 'a' : 'b';
    $seen_text .= isset($check_items['none' . $check_number]) ? 'c' : 'd';
    $seen_text .= empty($check_items[$check_number]) ? 'f' : 'g';
    $seen_text .= count($check_items);
    unset($check_items[$check_number]);
    $seen_text .= isset($check_items[$check_number]) ? 'a' : 'b';
    $seen_text .= $check_items['none' . $check_number] ?? 'i';
    unset($check_items['none' . $check_number]);
    $seen_text .= isset($check_items['none' . $check_number]) ? 'c' : 'd';
    $seen_text .= count($check_items) . ' ';
    unset($check_items[$check_number]);
    unset($check_items['never']);
}
echo $seen_text, "\n";
// A copy keeps what the emptied array had.
$first_map = ['one' => 1, 5 => 'five'];
$second_map = $first_map;
unset($first_map['one']);
unset($first_map[5]);
echo isset($first_map['one']) ? 'set' : 'not set', ' ', isset($second_map['one']) ? 'set' : 'not set', ' ';
echo $first_map[5] ?? 'none', ' ', $second_map[5] ?? 'none', ' ', count($first_map), count($second_map), "\n";
$first_map['one'] = 'again';
$first_map[] = 'next';
echo $first_map['one'], ' ', $first_map[6] ?? 'no 6', ' ', $first_map[0] ?? 'no 0', ' ', count($first_map), "\n";
// Strings made from a number of as many digits as the one before, and
// of more and fewer, into a variable and into an element.
$name_map = ['name' => ''];
$name_text = '';
$name_total = '';
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    $name_number = [7, 8, 42, 43, 1234, 5][$turn_index];
    $name_text = 'n' . $name_number;
    $name_map['name'] = 'm' . $name_number;
    $name_total .= $name_text . $name_map['name'] . (isset($name_map['m' . $name_number]) ? '+' : '-');
    $name_map['m' . $name_number] = $turn_index;
}
echo $name_total, ' ', count($name_map), "\n";
