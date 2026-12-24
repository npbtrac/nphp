<?php
// Whole-number keys of arrays that are not lists, read, written, opened,
// asked for and unset many times over: the place nphp keeps for a key
// must never answer for another key, another array, a place given back
// or an array that grew.
$number_map = [7 => 'seven', 71 => 'more', -3 => 'minus', 135 => 'far'];
$other_map = [7 => 'other seven', 71 => 'other more', 199 => 'other far'];
$read_total = '';
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    $read_total .= $number_map[7] . ' ' . $other_map[7] . ' ' . $number_map[71] . ' ' . $other_map[71] . ' ';
    $read_total .= ($number_map[-3] ?? 'none') . ' ' . ($other_map[-3] ?? 'none') . ' ';
    $read_total .= isset($number_map[199]) ? 'set ' : 'unset ';
    $read_total .= isset($other_map[199]) ? 'set ' : 'unset ';
    // 7 and 71 share a kept place of 64: each must find its own.
    $number_map[7] = 'seven ' . $turn_index;
    $other_map[71] = 'more ' . $turn_index;
    $read_total .= "\n";
}
echo $read_total;
// Unset, then set again: the key's place moves to the end.
unset($number_map[71]);
echo isset($number_map[71]) ? 'set' : 'unset', ' ', $number_map[71] ?? 'none', ' ', count($number_map), "\n";
$number_map[71] = 'again';
echo $number_map[71], ' ', $number_map[7], ' ', $number_map[135], "\n";
echo $number_map[-3], ' ', count($number_map), "\n";
// A copy is another array: writing one leaves the other.
$copied_map = $number_map;
$copied_map[7] = 'copied';
$copied_map[135] .= ' away';
echo $number_map[7], ' | ', $copied_map[7], ' | ', $number_map[135], ' | ', $copied_map[135], "\n";
// The array grows past its room, many times: every key still found.
$grown_map = [1000 => 0];
$grown_total = 0;
for ($turn_index = 0; $turn_index < 300; $turn_index++) {
    $grown_map[$turn_index * 64 + 5] = $turn_index;
    $grown_map[$turn_index * 3 + 1001] = -$turn_index;
    $grown_total += $grown_map[$turn_index * 64 + 5] + ($grown_map[($turn_index >> 1) * 64 + 5] ?? 7);
    $grown_total += $grown_map[$turn_index * 3 + 1001] + ($grown_map[$turn_index * 64 + 6] ?? 1);
    if ($turn_index % 7 == 3) {
        unset($grown_map[($turn_index - 2) * 64 + 5]);
        $grown_total += isset($grown_map[($turn_index - 2) * 64 + 5]) ? 1000000 : 0;
        $grown_total += $grown_map[($turn_index - 2) * 64 + 5] ?? 3;
    }
}
echo $grown_total, ' ', count($grown_map), "\n";
// Opened for writing: arrays inside, appended to and added up.
$group_map = [5 => ['a'], 69 => ['b'], 133 => ['c']];
for ($turn_index = 0; $turn_index < 5; $turn_index++) {
    $group_map[69][] = $turn_index;
    $group_map[5][$turn_index + 10] = $turn_index;
    $group_map[133 + $turn_index % 2 * 64][] = 'x';
    $group_map[261] ??= 0;
    $group_map[261] += count($group_map[69]) + count($group_map[5]);
}
echo count($group_map[5]), ' ', count($group_map[69]), ' ', count($group_map[133]), ' ', count($group_map[197]), ' ', $group_map[261], "\n";
// Keys as strings of digits are the same keys; other strings are not.
$mixed_map = [64 => 'number', 'k64' => 'text', '128' => 'digits'];
echo $mixed_map['64'], ' ', $mixed_map[128], ' ', $mixed_map['k64'], ' ', $mixed_map[0] ?? 'none', "\n";
// An emptied array, filled again with other keys.
$number_map = [];
$number_map[71] = 'new';
echo $number_map[7] ?? 'none', ' ', $number_map[71], ' ', $number_map[135] ?? 'none', "\n";
// In a function, with its own arrays each call.
function sum_places($first_key) {
    $place_map = [$first_key => 1, $first_key + 64 => 2, $first_key + 128 => 3];
    $place_total = 0;
    for ($place_index = 0; $place_index < 4; $place_index++) {
        $place_total += $place_map[$first_key] + $place_map[$first_key + 64] * 10;
        $place_total += ($place_map[$first_key + 192] ?? 0) + $place_map[$first_key + 128] * 100;
        $place_map[$first_key + 192] = 1000;
        unset($place_map[$first_key + 64]);
        $place_map[$first_key + 64] = $place_index;
    }
    return $place_total;
}
echo sum_places(3), ' ', sum_places(-200), ' ', sum_places(9000000000), "\n";
