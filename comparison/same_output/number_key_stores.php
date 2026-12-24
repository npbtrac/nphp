<?php
// Elements stored and taken out by a whole-number key in a loop of
// numbers: over an element, as a new one where the table has room and
// where it has none, after the same key was taken out, in a copy while
// the old array stays, in a table written in the script, in a list, with
// values that are numbers, strings and arrays, and the next key `[]`
// gets after each.
$stored_items = [];
$written_items = [7 => 1, 'name' => 2, 3 => 'three'];
$listed_items = [10, 20, 30];
$number_total = 0;
$text_total = '';
for ($turn_index = 0; $turn_index < 300; $turn_index++) {
    $key_number = $turn_index * 13 % 40;
    // A new element, then a number over it, read back by both ways.
    $stored_items[$key_number] = $turn_index;
    $number_total += $stored_items[$key_number];
    $stored_items[$key_number] = $turn_index + 1;
    $number_total += $stored_items[$key_number] + count($stored_items);
    // Taken out, asked for, put back: the last place and one before it.
    if ($turn_index % 3 == 0) {
        unset($stored_items[$key_number]);
        $number_total += isset($stored_items[$key_number]) ? 1000 : 1;
        $number_total += $stored_items[$key_number] ?? 7;
        unset($stored_items[$key_number]);
        $stored_items[$key_number] = -$turn_index;
        $number_total += $stored_items[$key_number];
    }
    if ($turn_index % 7 == 0) {
        unset($stored_items[($key_number + 20) % 40]);
        $number_total += empty($stored_items[($key_number + 20) % 40]) ? 3 : 4;
        $number_total += count($stored_items);
    }
    // A string and an array where a number was, and a number over them.
    if ($turn_index % 5 == 0) {
        $stored_items[$key_number] = 'text' . $turn_index;
        $text_total .= $stored_items[$key_number];
        $stored_items[$key_number] = $turn_index;
        $stored_items[$key_number + 100] = [$turn_index, $key_number];
        $number_total += $stored_items[$key_number + 100][1];
        $stored_items[$key_number + 100] = 5;
        $number_total += $stored_items[$key_number + 100];
        unset($stored_items[$key_number + 100]);
    }
    // A copy that is written to is another array; the old one stays.
    if ($turn_index % 11 == 0) {
        $copied_items = $stored_items;
        $copied_items[$key_number] = 77;
        $copied_items[500 + $turn_index] = 1;
        unset($copied_items[($key_number + 1) % 40]);
        $number_total += $copied_items[$key_number] + count($copied_items);
        $number_total += ($stored_items[$key_number] ?? 0) + count($stored_items);
        $number_total += isset($stored_items[500 + $turn_index]) ? 1000 : 2;
    }
    // A table written in the script is copied by its first write.
    $changed_items = $written_items;
    $changed_items[7] = $turn_index;
    $changed_items[$key_number + 8] = $key_number;
    unset($changed_items[3]);
    $number_total += $changed_items[7] + $changed_items[$key_number + 8] + count($changed_items);
    $number_total += $written_items[7] + count($written_items);
    $text_total .= $written_items[3] ?? '-';
    // A list: over an element, at its end, past its end, below 0.
    $made_items = $listed_items;
    $made_items[1] = $turn_index;
    $made_items[3] = $turn_index + 1;
    $made_items[] = 4;
    $number_total += $made_items[1] + $made_items[3] + $made_items[4] + count($made_items);
    if ($turn_index % 4 == 0) {
        $made_items[$key_number + 9] = 6;
        $made_items[-$key_number - 1] = 8;
        $made_items[] = 9;
        $number_total += $made_items[$key_number + 10] + $made_items[-$key_number - 1];
        unset($made_items[$key_number + 9]);
        unset($made_items[0]);
        $number_total += count($made_items) + ($made_items[0] ?? 50);
    }
    $number_total += $listed_items[1] + count($listed_items);
    // The next key after a store by a number, and after one is taken out.
    $next_items = [];
    $next_items[$key_number] = 1;
    $next_items[] = 2;
    $number_total += $next_items[$key_number + 1];
    unset($next_items[$key_number + 1]);
    $next_items[] = 3;
    $number_total += $next_items[$key_number + 2] + count($next_items);
    unset($next_items[$key_number]);
    unset($next_items[$key_number + 2]);
    $number_total += count($next_items);
    $next_items[$key_number] = 4;
    $number_total += $next_items[$key_number] + count($next_items);
}
// Many keys in one table: it grows, and each key keeps its element.
$wide_items = [1 => 1];
for ($key_number = 2; $key_number < 400; $key_number++) {
    $wide_items[$key_number * 3] = $key_number;
    if ($key_number % 3 == 0) {
        unset($wide_items[$key_number]);
    }
}
for ($key_number = 0; $key_number < 1300; $key_number++) {
    $number_total += $wide_items[$key_number] ?? 1;
}
// Elements read by a key written in the script and added at once: whole
// numbers, and the values that are added another way.
$mixed_items = ['whole' => 3, 'text' => '12', 'half' => 1.5, 'truth' => true, 'none' => null, 4 => 9, 5 => '7', 6 => 2.25, 8 => false];
$mixed_total = 0;
for ($turn_index = 0; $turn_index < 200; $turn_index++) {
    $mixed_total += $mixed_items['whole'];
    $mixed_total += $mixed_items[4];
    $mixed_total += $mixed_items['text'] + $mixed_items[5];
    $mixed_total += $mixed_items['truth'] + $mixed_items[8];
    $mixed_total += $mixed_items['none'];
    $mixed_total += $mixed_items['missing'] ?? 2;
    $mixed_total += $mixed_items[40] ?? 3;
    if ($turn_index % 50 == 49) {
        $mixed_total += $mixed_items['half'] + $mixed_items[6];
        $mixed_items['whole'] = $mixed_items['whole'] + 1;
        $mixed_items[4] = 'nine';
        $mixed_items[4] = 4 + $turn_index;
        unset($mixed_items['text']);
        $mixed_items['text'] = $turn_index;
    }
    $whole_number = $mixed_items['whole'];
    $keyed_number = $mixed_items[4];
    $mixed_total += $whole_number + $keyed_number;
}
echo $mixed_total, ' ', count($mixed_items), "\n";
echo $number_total, ' ', count($stored_items), ' ', count($wide_items), "\n";
echo $text_total, "\n";
