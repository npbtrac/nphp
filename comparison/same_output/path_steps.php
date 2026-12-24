<?php
// Reads and changes along a path of keys, in a loop of numbers: arrays
// that are there, that are made on the way, that a copy shares, and
// what is no array at all.
$group_items = [];
$copied_items = [];
$seen_total = 0;
$seen_text = '';
for ($turn_index = 0; $turn_index < 9; $turn_index++) {
    $group_key = $turn_index % 3;
    $group_items[$group_key]['total'] ??= 0;
    $group_items[$group_key]['total'] += $turn_index;
    $group_items[$group_key]['count'] = ($group_items[$group_key]['count'] ?? 0) + 1;
    $group_items[$group_key]['name'] = 'g' . $group_key;
    $group_items[$group_key]['list'][] = $turn_index;
    $group_items['deep']['one']['two'] = $turn_index;
    $seen_total += $group_items[$group_key]['total'] + $group_items['deep']['one']['two'];
    $seen_total += isset($group_items[$group_key]['list'][1]) ? 10 : 1;
    $seen_total += $group_items[$group_key]['none']['more'] ?? 100;
    if ($turn_index == 4) {
        $copied_items = $group_items;
    }
    if ($turn_index == 6) {
        unset($group_items[1]['list'][0]);
        unset($group_items[2]['name']);
        unset($group_items['none']['at']['all']);
    }
    $seen_text .= $group_items[$group_key]['name'] ?? '-';
    $seen_text .= count($group_items[$group_key]['list']);
}
echo $seen_total, ' ', $seen_text, "\n";
echo $group_items[0]['total'], ' ', $group_items[1]['count'], ' ', count($group_items[1]['list']), ' ', count($group_items), "\n";
echo $copied_items[1]['total'], ' ', $copied_items[2]['name'], ' ', count($copied_items[1]['list']), ' ', $copied_items['deep']['one']['two'], "\n";
// A path through what is no array.
$plain_items = ['number' => 5, 'text' => 'abc', 'none' => null];
$plain_total = '';
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $plain_total .= $plain_items['text'][$turn_index] ?? '?';
    $plain_total .= $plain_items['number'][$turn_index] ?? '!';
    $plain_total .= $plain_items['none']['more'][$turn_index] ?? '~';
    $plain_items['none']['more'][$turn_index] = $turn_index;
    $plain_total .= count($plain_items['none']['more']);
}
echo $plain_total, "\n";
function count_groups($turn_count) {
    $group_items = [];
    for ($turn_index = 0; $turn_index < $turn_count; $turn_index++) {
        $group_items[$turn_index % 2]['seen'][$turn_index % 3] ??= 0;
        $group_items[$turn_index % 2]['seen'][$turn_index % 3]++;
        $group_items[$turn_index % 2]['text'] ??= '';
        $group_items[$turn_index % 2]['text'] .= $turn_index;
    }
    return $group_items[0]['text'] . ':' . $group_items[1]['text'] . ':' . $group_items[0]['seen'][0] . $group_items[1]['seen'][2];
}
echo count_groups(10), ' ', count_groups(4), "\n";
