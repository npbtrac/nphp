<?php
// Keys written in the script, looked up again and again in several
// arrays: the place nphp keeps for a key of one array must never answer
// for another array, another key, a key taken out or an array that grew.
$first_map = ['name' => 'first', 'size' => 1, 'kind' => 'a'];
$second_map = ['size' => 2, 'kind' => 'b', 'name' => 'second'];
$read_text = '';
for ($turn_index = 0; $turn_index < 5; $turn_index++) {
    $read_text .= $first_map['name'] . $second_map['name'] . $first_map['size'] . $second_map['size'];
    $read_text .= ($first_map['none'] ?? '-') . (isset($second_map['kind']) ? '+' : '-');
    $first_map['size'] = $first_map['size'] + $second_map['size'];
    $second_map['name'] = 'second ' . $turn_index;
    if ($turn_index == 1) {
        // Taken out: the others move no place, the key is gone.
        unset($first_map['name']);
        $read_text .= isset($first_map['name']) ? 'still' : 'gone';
        $read_text .= $first_map['kind'] . $first_map['size'];
        $first_map['name'] = 'back';
    }
    if ($turn_index == 2) {
        // Grown past its room: every key at a new block.
        for ($fill_index = 0; $fill_index < 40; $fill_index++) {
            $second_map['fill' . $fill_index] = $fill_index;
        }
        $read_text .= $second_map['fill7'] . $second_map['kind'] . count($second_map);
    }
    if ($turn_index == 3) {
        // A copy written to is another array.
        $copied_map = $second_map;
        $copied_map['name'] = 'copied';
        $copied_map['size'] = 9;
        $read_text .= $copied_map['name'] . $second_map['name'] . $copied_map['size'] . $second_map['size'];
    }
    $read_text .= "\n";
}
echo $read_text;
// Written again in each turn, with values worked out: the same keys at
// the same places of a new array.
$sum_total = 0;
for ($turn_index = 0; $turn_index < 50; $turn_index++) {
    $made_map = ['low' => $turn_index, 'high' => $turn_index * 2, 5 => 1];
    $other_map = ['high' => 1, 'low' => 2];
    $sum_total += $made_map['high'] - $made_map['low'] + $made_map[5] + $other_map['high'] * 100 + $other_map['low'] * 1000;
    $made_map['low'] = 0;
    $sum_total += $made_map['low'] + ($made_map['none'] ?? 3);
}
echo $sum_total, "\n";
// Inside other arrays, by paths of keys.
$tree_map = [];
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $branch_key = $turn_index % 3;
    $tree_map[$branch_key]['count'] ??= 0;
    $tree_map[$branch_key]['count'] += 1;
    $tree_map[$branch_key]['last']['turn'] = $turn_index;
    $tree_map['all']['count'] = ($tree_map['all']['count'] ?? 0) + $tree_map[$branch_key]['last']['turn'];
}
echo $tree_map[0]['count'], $tree_map[1]['count'], $tree_map[2]['count'], ' ', $tree_map[2]['last']['turn'], ' ', $tree_map['all']['count'], "\n";
