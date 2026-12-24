<?php
// Arrays written in the script and made again each turn, whose copy a
// compiled program writes over where it is: lists and tables, values that
// are strings and arrays, and copies that were changed since or that
// something else uses.
$item_total = 0;
$text_total = '';
$kept_pair = [];
for ($turn_index = 0; $turn_index < 60; $turn_index++) {
    $first_number = $turn_index * 7 % 11;
    $second_number = $turn_index * 5 % 13;
    $number_pair = [$first_number, $second_number];
    $number_map = ['first' => $first_number, 'second' => $second_number, 7 => 1];
    $old_form = array($second_number, 'name' => 'n' . $first_number);
    $text_pair = ['t' . $first_number, 'u' . $second_number, [$first_number]];
    $mixed_map = ['a' => 1, 'b' => $first_number, 'c' => 'text', 'd' => [1, 2], 'e' => null, 'f' => 1.5];
    $item_total += $number_pair[0] + $number_pair[1] + $number_map['second'] + $number_map[7] + $old_form[0];
    $item_total += $mixed_map['a'] + $mixed_map['b'] + count($mixed_map['d']) + count($text_pair[2]);
    $text_total .= $old_form['name'] . $text_pair[0] . $text_pair[1] . $mixed_map['c'];
    // The copy is changed in every way before it is made again.
    if ($turn_index % 7 == 1) {
        $number_pair[] = 3;
        $number_map['third'] = 3;
        $mixed_map['a'] = 'changed';
        $mixed_map['d'][] = 3;
    }
    if ($turn_index % 7 == 2) {
        unset($number_pair[1]);
        unset($number_map['first']);
        unset($mixed_map['c']);
        $mixed_map['c'] = 'again';
    }
    if ($turn_index % 7 == 3) {
        $number_map[7] = 'seven';
        $number_map['first'] = [$turn_index];
        $old_form['name'] = $turn_index;
        $text_pair[0] = $turn_index;
        $mixed_map['e'] = 'not null';
        $mixed_map['f'] = [1.5];
    }
    if ($turn_index % 7 == 4) {
        // Something else uses the copy: it is left as it is.
        $kept_pair = $number_pair;
        $kept_map = $number_map;
        $kept_mixed = $mixed_map;
    }
    if ($turn_index % 7 == 5) {
        unset($number_map['first']);
        $number_map['other'] = 1;
        $number_pair = 'no array';
        $old_form = null;
    }
    if ($turn_index % 7 == 6) {
        $item_total += $kept_pair[0] + $kept_map['first'] + $kept_mixed['b'] + count($kept_mixed);
    }
    $item_total += count($number_map) + count($mixed_map);
}
echo $item_total, ' ', count($kept_pair), ' ', $kept_map['second'], ' ', $kept_mixed['c'], "\n";
echo $text_total, "\n";
// The same array written twice, and two that differ by a key or by a
// value written in the script.
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    $shape_items = ['a' => $turn_index, 'b' => 2];
    $text_total = $shape_items['a'] . $shape_items['b'];
    $shape_items = ['a' => $turn_index, 'c' => 2];
    $text_total .= $shape_items['a'] . ($shape_items['b'] ?? '-') . $shape_items['c'];
    $shape_items = ['a' => $turn_index, 'c' => 3];
    $text_total .= $shape_items['c'];
    $shape_items = [5 => $turn_index, 'c' => 3];
    $text_total .= $shape_items[5] . ($shape_items['a'] ?? '-');
    $shape_items = [$turn_index, 3];
    $text_total .= $shape_items[0] . $shape_items[1];
    $shape_items = [$turn_index, 4];
    $text_total .= $shape_items[1];
    echo $text_total, ' ';
}
echo "\n";
