<?php
// `(array)` in a loop, into a variable that held an array before: one
// nothing else uses, one a copy shares, one that is no list; arrays as
// conditions; and arrays that constants hold, read and counted each turn.
const KNOWN_LIST = [3, 5, 8];
const KNOWN_TABLE = ['first' => 1, 'more' => [4, 5]];
define('MADE_LIST', [[], [1], [1, 2]]);
$cast_total = 0;
$cast_text = '';
$kept_items = [];
for ($turn_index = 0; $turn_index < 30; $turn_index++) {
    $kind_number = $turn_index % 5;
    $cast_items = (array) $turn_index;
    $cast_total += $cast_items[0] + count($cast_items);
    if ($kind_number == 1) {
        $kept_items = $cast_items;
    }
    if ($kind_number == 2) {
        $cast_items['label'] = 'x';
        $cast_items[] = $turn_index;
    }
    if ($kind_number == 3) {
        $cast_items = 'text' . $turn_index;
    }
    if ($kind_number == 4) {
        $cast_items = [[1, 2], 'k' => 'v'];
    }
    $cast_text .= count($kept_items) . ($kept_items[0] ?? '-');
    $cast_items = (array) ($turn_index * 2);
    $cast_total += $cast_items[0] * count($cast_items);
    $float_items = (array) ($turn_index / 4);
    $text_items = (array) ('t' . $turn_index);
    $null_items = (array) null;
    $same_items = (array) $cast_items;
    $cast_text .= $float_items[0] . $text_items[0] . count($null_items) . $same_items[0] . ' ';
    $picked_items = MADE_LIST[$turn_index % 3];
    if ($picked_items) {
        $cast_total += 100 + count($picked_items);
    } else {
        $cast_total += 1;
    }
    $cast_total += $null_items ? 1000 : 2;
    $cast_total += !$cast_items ? 1000 : 3;
    $cast_total += $picked_items && $turn_index % 2 ? 7 : 11;
    $cast_total += KNOWN_LIST[$turn_index % 3] + count(KNOWN_LIST) + count(KNOWN_TABLE) + count(KNOWN_TABLE['more']);
    $cast_total += KNOWN_TABLE['more'][$turn_index % 2] + KNOWN_TABLE['first'] + count(MADE_LIST) + count(MADE_LIST, 1);
    $read_items = KNOWN_LIST;
    $read_items[] = $turn_index;
    $cast_total += count($read_items) + count(KNOWN_LIST) + $read_items[3];
    while ($picked_items) {
        unset($picked_items[count($picked_items) - 1]);
        $cast_total += 13;
    }
}
echo $cast_total, "\n", $cast_text, "\n";
echo count($kept_items), ' ', $kept_items[0], ' ', count(KNOWN_LIST), ' ', KNOWN_LIST[2], ' ', count($read_items), "\n";
function cast_numbers($turn_count) {
    $cast_total = 0;
    $held_items = [];
    for ($turn_index = 0; $turn_index < $turn_count; $turn_index++) {
        $local_items = (array) $turn_index;
        if ($turn_index % 3 == 0) {
            $held_items[] = $local_items;
        }
        $cast_total += $local_items[0] + count($held_items) + ($held_items ? 1 : 0);
    }
    return $cast_total . ':' . count($held_items) . ':' . ($held_items[1][0] ?? 'none');
}
echo cast_numbers(10), ' ', cast_numbers(1), ' ', cast_numbers(0), "\n";
