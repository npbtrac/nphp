<?php
// Tables of a few keys that are whole numbers, written, taken out and
// written again: nphp looks through such a table with no hash, and one
// that is emptied starts again from its first place.
$check_items = [];
$key_total = 0;
for ($turn_index = 0; $turn_index < 60; $turn_index++) {
    $check_number = ($turn_index * 37) % 101 + 5;
    // One key, in and out, as the table is emptied each time.
    $check_items[$check_number] = $check_number;
    $key_total += isset($check_items[$check_number]) ? 1 : 0;
    $key_total += $check_items[$check_number] ?? 1000;
    unset($check_items[$check_number]);
    $key_total += isset($check_items[$check_number]) ? 100000 : 0;
    $key_total += count($check_items);
}
echo $key_total, ' ', count($check_items), "\n";

// Up to five keys, some below 0, taken out in another order than they
// were written in: the places taken out are passed by.
$small_items = [];
$small_text = '';
for ($turn_index = 0; $turn_index < 40; $turn_index++) {
    $first_key = $turn_index % 9 - 4;
    $second_key = ($turn_index * 5) % 11 + 100;
    $third_key = $turn_index % 3 * 1000000007;
    $small_items[$first_key] = $turn_index;
    $small_items[$second_key] = 'two' . $turn_index;
    $small_items[$third_key] = [$turn_index];
    $small_text .= count($small_items) . ':';
    $small_text .= ($small_items[$first_key] ?? '-') . ($small_items[$second_key] ?? '-');
    $small_text .= isset($small_items[$third_key]) ? count($small_items[$third_key]) : '-';
    if ($turn_index % 2) {
        unset($small_items[$second_key]);
    }
    if ($turn_index % 3 == 0) {
        unset($small_items[$first_key]);
    }
    if ($turn_index % 5 == 4) {
        unset($small_items[$third_key]);
        unset($small_items[$third_key]);
    }
    $small_text .= isset($small_items[$first_key]) ? 'a' : 'b';
    $small_text .= isset($small_items[$second_key]) ? 'c' : 'd';
    $small_text .= isset($small_items[$third_key]) ? 'e' : 'f';
    if ($turn_index % 10 == 9) {
        $small_text .= ' ' . count($small_items) . "\n";
        $small_items = [];
    }
}
echo $small_text;

// A string's key among the numbers, and a number's string as a key.
$mixed_items = [];
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $mixed_items[$turn_index % 3] = $turn_index;
    $mixed_items['k' . $turn_index % 2] = $turn_index * 2;
    $mixed_items['' . ($turn_index % 3 + 10)] = 'n' . $turn_index;
    echo $mixed_items[$turn_index % 3], ' ', $mixed_items['k' . $turn_index % 2], ' ', $mixed_items[$turn_index % 3 + 10], ' ';
    unset($mixed_items[$turn_index % 3]);
    echo isset($mixed_items[$turn_index % 3]) ? 'in' : 'out', ' ', count($mixed_items), "\n";
    if ($turn_index % 4 == 3) {
        unset($mixed_items['k0']);
        unset($mixed_items['k1']);
        unset($mixed_items[10]);
        unset($mixed_items[11]);
        unset($mixed_items[12]);
        echo count($mixed_items), "\n";
    }
}

// The key after the last one, in a table emptied and filled again.
$next_items = [];
$next_items[5] = 'five';
unset($next_items[5]);
$next_items[] = 'six';
$next_items[2] = 'two';
unset($next_items[6]);
unset($next_items[2]);
$next_items[] = 'seven';
$next_items[-3] = 'below';
$next_items[] = 'eight';
echo isset($next_items[6]) ? 'in' : 'out', ' ', $next_items[7], ' ', $next_items[-3], ' ', $next_items[8], ' ', count($next_items), "\n";

// Two variables on one table: the one written to gets its own.
$shared_items = [];
$shared_items[4] = 'four';
$other_items = $shared_items;
unset($shared_items[4]);
$shared_items[9] = 'nine';
$other_items[4] = 'changed';
echo count($shared_items), ' ', count($other_items), ' ', $shared_items[9], ' ', $other_items[4], ' ', isset($shared_items[4]) ? 'in' : 'out', "\n";
