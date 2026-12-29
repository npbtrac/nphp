<?php
// Short strings split and changed in registers, and elements made numbers
// whose strings the next split writes over.
function show_text($shown_text) { echo '[', $shown_text, ']'; }
$line_items = ['', ',', 'a', 'a,b', ',a', 'a,', ',,', 'one,two,three', '12345678,1234567',
    '1234567890123456', '123456789012345,', ',123456789012345', '1,2,3,4,5,6,7,8,9', "\0,\0", 'abcdefghi,jklmnopqrstuv'];
$part_list = [];
$number_total = 0;
for ($round_index = 0; $round_index < 3; $round_index++) {
    foreach ($line_items as $line_text) {
        $part_list = explode(',', $line_text);
        echo count($part_list), ':', implode('|', $part_list), "\n";
        $number_total += (int) $part_list[0] + (int) $part_list[count($part_list) - 1];
        $kept_part = $part_list[0];
        $number_total += (float) $part_list[0];
        if ((bool) $part_list[0]) { $number_total++; }
        $other_list = explode(',', $line_text, 2);
        echo $kept_part, count($other_list), count(explode(',', $line_text, -1)), "\n";
    }
}
echo $number_total, "\n";
foreach (['item', 'i', 'm', 'te', '', 'items and more th', 'x', "\0", 'aa'] as $searched_text) {
    foreach (['', 'n', 'no. ', '12345678', '1234567890123456', '12345678901234567', "\0"] as $replacing_text) {
        foreach (['item42', '42item', 'item', 'itemitem', '1234567890item', '123456789012item', 'ite', '', 'aaa', "a\0b",
            'ititem', 'items and more th', 'an item in a long string of words'] as $text_value) {
            $made_text = str_replace($searched_text, $replacing_text, $text_value, $found_count);
            show_text($made_text);
            echo $found_count, str_replace($searched_text, $replacing_text, $text_value) === $made_text ? '' : 'other', "\n";
        }
    }
}
// Over one variable, whose string each turn changes.
for ($turn_index = 0; $turn_index < 40; $turn_index++) {
    $label_text = 'item' . $turn_index * 37;
    $label_text = str_replace('item', 'number ', $label_text);
    $pair_list = explode(' ', $label_text);
    $number_total += (int) $pair_list[1];
    $first_part = $pair_list[1];
    $pair_list = explode(' ', "$turn_index $first_part");
    echo $first_part, '-', $pair_list[0], '-', $pair_list[1], ' ';
}
echo $number_total, "\n";
