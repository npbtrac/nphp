<?php
// Arrays a path of keys makes, in a loop of numbers: on a variable that
// holds nothing or null, with keys that are numbers, strings and `[]`,
// made and freed again and again with the same keys and with others.
$seen_total = 0;
$seen_text = '';
for ($turn_index = 0; $turn_index < 40; $turn_index++) {
    $key_number = $turn_index % 7;
    $made_items['a']['b'][] = $turn_index;
    $seen_total += $made_items['a']['b'][0] + count($made_items['a']);
    unset($made_items);
    $made_items[$key_number]['total'][$key_number - 3] = $turn_index;
    $seen_total += $made_items[$key_number]['total'][$key_number - 3];
    $seen_total += $made_items[$key_number]['none'][0] ?? 1000;
    $seen_total += isset($made_items[$key_number - 1]['total']) ? 5 : 7;
    $made_items = null;
    $made_items[][][] = $key_number;
    $made_items[][5][] = $key_number + 1;
    $seen_total += $made_items[0][0][0] + $made_items[1][5][0] + count($made_items);
    unset($made_items);
    $made_items[-4]['x'] = 1;
    $made_items[-4]['x'] += $turn_index;
    $made_items[-4]['x']++;
    $made_items[] = 2;
    $seen_total += $made_items[-4]['x'] + $made_items[-3];
    unset($made_items);
    if ($turn_index % 2 == 0) {
        $made_items['a']['c'] = 'text' . $turn_index;
        $seen_text .= $made_items['a']['c'];
    } else {
        $made_items['b']['a'] = $turn_index;
        $seen_total += $made_items['b']['a'];
    }
    unset($made_items);
    $made_items['a key that is longer than what a kept block keeps']['b'] = $turn_index;
    $seen_total += $made_items['a key that is longer than what a kept block keeps']['b'];
    unset($made_items);
    $made_items['a key that is longer than what a kept block holds']['b'] = 1;
    $seen_total += count($made_items) + ($made_items['a key that is longer than what a kept block keeps']['b'] ?? 50);
    unset($made_items);
}
echo $seen_total, ' ', $seen_text, "\n";
// One element of each kind as the one a made array has.
$kind_text = '';
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $kind_items['k'][$turn_index % 3] = [$turn_index, 'in' => $turn_index * 2];
    $kind_text .= $kind_items['k'][$turn_index % 3]['in'] . count($kind_items['k'][$turn_index % 3]);
    unset($kind_items);
    $kind_items['k']['f'] = $turn_index / 4;
    $kind_text .= $kind_items['k']['f'] . ',';
    unset($kind_items);
    $kind_items['k']['n'] = null;
    $kind_text .= isset($kind_items['k']['n']) ? 'set' : (count($kind_items['k']) . 'null');
    $kind_items = null;
    $kind_items['k']['t'] = $turn_index > 5;
    $kind_text .= $kind_items['k']['t'] ? 'T' : 'F';
    unset($kind_items);
    $kind_items[7][] = $kind_text;
    $kind_items[7][] = $kind_items[7][0][0];
    $kind_text .= $kind_items[7][1];
    unset($kind_items);
}
echo $kind_text, "\n";
// A path through an array a copy shares, and an array as its own value.
$shared_text = '';
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    $first_items['a']['b'] = $turn_index;
    $second_items = $first_items;
    $second_items['a']['b'] += 10;
    $second_items['a']['c'][] = $turn_index;
    $inner_items = $second_items['a'];
    $second_items['a']['b']++;
    $second_items['a']['self'] = $second_items;
    $second_items['a']['self']['a']['b'] = 'deep';
    $shared_text .= $first_items['a']['b'] . '/' . $second_items['a']['b'] . '/' . $inner_items['b'] . '/'
        . count($first_items['a']) . count($second_items['a']) . count($inner_items)
        . $second_items['a']['self']['a']['b'] . count($second_items['a']['self']['a']) . ' ';
    unset($first_items['a']['b']);
    $shared_text .= count($first_items['a']) . count($second_items['a']['self']['a']) . ' ';
    unset($first_items, $second_items, $inner_items);
}
echo $shared_text, "\n";
// Numbers that grow past a whole number, and keys a variable holds that
// are no whole numbers.
$wide_items = [];
$wide_text = '';
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $wide_items['n']['most'] = 9223372036854775806 + ($turn_index % 2);
    $wide_items['n']['most'] += $turn_index;
    $wide_text .= $wide_items['n']['most'] . ' ';
    $wide_items['n']['step'] = 9223372036854775807 - $turn_index % 2;
    $wide_items['n']['step']++;
    $wide_text .= $wide_items['n']['step'] . ' ';
    $wide_items['n']['less'] = -9223372036854775807 - 1;
    $wide_items['n']['less'] -= $turn_index;
    $wide_text .= $wide_items['n']['less'] . ' ';
    $text_key = 'k' . $turn_index;
    $number_text = '' . ($turn_index + 2);
    $wide_items[$text_key][$number_text] = $turn_index;
    $wide_items[$text_key][$turn_index + 2] += 5;
    $wide_items[$turn_index > 1][(float) $turn_index] = $turn_index;
    $wide_text .= $wide_items[$text_key][$number_text] . count($wide_items[$text_key]) . count($wide_items) . ' ';
}
echo $wide_text, "\n";
echo count($wide_items[0]), count($wide_items[1]), $wide_items[1][1], ' ', $wide_items[0][0], "\n";
// Many tables and many keys at once: each key found again in its own
// table, whichever was read last.
$many_items = [];
$many_total = 0;
for ($turn_index = 0; $turn_index < 3000; $turn_index++) {
    $table_number = ($turn_index * 7) % 61;
    $key_number = ($turn_index * 13) % 97 - 20;
    $many_items[$table_number][$key_number] = $turn_index;
    $many_items[$table_number]['sum'] ??= 0;
    $many_items[$table_number]['sum'] += $key_number;
    $many_total += $many_items[($turn_index * 3) % 61][($turn_index * 5) % 97 - 20] ?? -1;
    $many_total += $many_items[$table_number][$key_number] + $many_items[$table_number]['sum'];
    if ($turn_index % 11 == 0) {
        unset($many_items[$table_number][$key_number]);
        $many_total += isset($many_items[$table_number][$key_number]) ? 1 : 2;
    }
    if ($turn_index % 501 == 500) {
        unset($many_items[$table_number]);
        $many_total += count($many_items);
    }
}
echo $many_total, ' ', count($many_items), ' ', count($many_items[3]), "\n";
function make_paths($turn_count) {
    $path_total = 0;
    for ($turn_index = 0; $turn_index < $turn_count; $turn_index++) {
        $local_items['p'][$turn_index % 4]['q'] = $turn_index;
        $path_total += $local_items['p'][$turn_index % 4]['q'] + count($local_items['p']);
        if ($turn_index % 5 == 4) {
            unset($local_items);
        }
    }
    return $path_total;
}
echo make_paths(23), ' ', make_paths(1), ' ', make_paths(0), "\n";
