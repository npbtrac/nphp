<?php
// Arrays of one element inside each other, made and freed in a loop
// (`$group['a']['b'][] = ...; unset($group);`): with the same keys and
// with others, with whole numbers as keys, with strings and arrays as
// values, and with an inner array something else still uses.
$item_total = 0;
$text_total = '';
$kept_inner = [];
for ($turn_index = 0; $turn_index < 60; $turn_index++) {
    $item_number = $turn_index * 7 % 10;
    $new_group['a']['b'][] = $item_number;
    $item_total += $new_group['a']['b'][0] + count($new_group) + count($new_group['a']);
    if ($turn_index % 4 == 1) {
        $new_group['a']['b'][] = 'text ' . $item_number;
        $text_total .= $new_group['a']['b'][1] . ' ';
    }
    if ($turn_index % 6 == 2) {
        $new_group['a']['c'] = $turn_index;
        $new_group['z'] = [$turn_index];
        $item_total += $new_group['a']['c'] + $new_group['z'][0];
    }
    if ($turn_index % 5 == 3) {
        // Something else uses the inner array when the outer one goes.
        $kept_inner = $new_group['a'];
    }
    unset($new_group);
    // Other keys, in the place of the first ones.
    $other_group['b']['a'][] = $item_number + 1;
    $item_total += $other_group['b']['a'][0];
    $other_group = null;
    // Whole numbers as keys, and a key made each time.
    $number_group[3][$item_number][] = $turn_index;
    $item_total += $number_group[3][$item_number][0];
    unset($number_group);
    $made_group['k' . $item_number]['inner'][] = 'v' . $turn_index;
    $text_total .= $made_group['k' . $item_number]['inner'][0];
    unset($made_group);
    // A string and a list as the one value.
    $text_group['a'] = 'value ' . $turn_index;
    $text_total .= $text_group['a'][6];
    unset($text_group);
    $list_group['a'] = [$item_number, [$item_number]];
    $item_total += $list_group['a'][1][0];
    unset($list_group);
}
echo $item_total, ' ', count($kept_inner), ' ', $kept_inner['b'][0], "\n";
echo $text_total, "\n";
// Lists made by `[] =` on a variable with no value, kept and freed.
$list_total = 0;
for ($turn_index = 0; $turn_index < 30; $turn_index++) {
    $made_list[] = $turn_index;
    $made_list[] = 'two';
    $list_total += count($made_list) + $made_list[0];
    if ($turn_index % 7 == 0) {
        $made_list[] = [$turn_index];
        $made_list[] = 4;
        $made_list[] = 5;
        $list_total += count($made_list);
    }
    $made_list = null;
    $empty_list = [];
    $empty_list[] = $turn_index;
    $list_total += $empty_list[0];
}
echo $list_total, "\n";
// A new array in a place that holds a value that is none.
$plain_text = 'abc';
$plain_number = 5;
$held_items = ['a' => null];
$held_items['a']['b'][] = 1;
$held_items['n'][2][] = 2;
echo count($held_items), ' ', $held_items['a']['b'][0], ' ', $held_items['n'][2][0], "\n";
