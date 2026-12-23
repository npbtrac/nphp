<?php
// The first element of an array with no room yet, by every kind of key,
// and the key `[] = ...` takes after it; arrays made on the way to what
// is written, and let go of at once.
$key_total = 0;
$text_total = '';
for ($turn_index = 0; $turn_index < 30; $turn_index++) {
    $text_first = [];
    $text_first['name'] = $turn_index;
    $text_first[] = 'next';
    $zero_first = [];
    $zero_first[0] = 'zero';
    $zero_first[] = $turn_index;
    $far_first = [];
    $far_first[$turn_index + 3] = 'far';
    $far_first[] = 'after';
    $low_first = [];
    $low_first[-5 - $turn_index] = 'low';
    $low_first[] = 'after';
    $joined_first = [];
    $joined_first['k' . $turn_index] = [$turn_index];
    $key_total += $text_first['name'] + $zero_first[1] + count($far_first) + count($low_first);
    $text_total .= $text_first[0] . $zero_first[0] . $far_first[$turn_index + 4];
    $text_total .= isset($far_first[0]) ? 'set' : '.';
    $text_total .= isset($low_first[-4 - $turn_index]) ? $low_first[-4 - $turn_index] : 'none';
    $text_total .= isset($low_first[0]) ? 'zero' : '.';
    $text_total .= $joined_first['k' . $turn_index][0];
    // Three arrays made by one statement, read, and let go of.
    $new_group['a']['b'][] = $turn_index;
    $new_group['a']['c'][2] = 'two';
    $new_group['a']['c'][] = 'three';
    $new_group[7][$turn_index]['deep'] = $turn_index * 2;
    $key_total += $new_group['a']['b'][0] + count($new_group) + count($new_group['a']);
    $key_total += $new_group[7][$turn_index]['deep'];
    $text_total .= $new_group['a']['c'][3] . count($new_group['a']['c']);
    unset($new_group);
    // An array with no element that another variable uses too.
    $shared_empty = [];
    $other_empty = $shared_empty;
    $other_empty['own'] = 1;
    $shared_empty[] = 'list';
    $key_total += count($shared_empty) + count($other_empty) + $other_empty['own'];
    $text_total .= $shared_empty[0] . (isset($shared_empty['own']) ? 'both' : '.');
    // One whose elements were all taken out keeps its next key.
    $worn_list = [1, 2, 3];
    unset($worn_list[2], $worn_list[1], $worn_list[0]);
    $worn_list[] = 'fourth';
    $text_total .= count($worn_list) . (isset($worn_list[3]) ? $worn_list[3] : 'none');
    $worn_table = ['a' => 1];
    unset($worn_table['a']);
    $worn_table['b'] = 2;
    $worn_table[] = 3;
    $key_total += $worn_table['b'] + $worn_table[0] + count($worn_table);
    // (array) of what is no array.
    $cast_number = (array) $turn_index;
    $cast_text = (array) ('t' . $turn_index);
    $cast_null = (array) null;
    $cast_number[] = 'more';
    $cast_null[] = 'first';
    $key_total += $cast_number[0] + count($cast_number) + count($cast_null);
    $text_total .= $cast_text[0] . $cast_number[1] . $cast_null[0] . ' ';
}
echo $key_total, "\n", $text_total, "\n";
