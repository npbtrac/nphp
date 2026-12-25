<?php
// Large arrays, improvement 18.3 (#242): tables of up to 100,000 keys,
// more than nphp keeps places for, whose keys are found by their hash
// alone; keys taken out and written again, so that the places of a
// table are closed up many times; keys of 1 to 100 bytes; keys that
// share a place of the index; a large table copied, then changed; the
// last elements taken out, then others added; a string made bit by bit
// through blocks of every size. Numbers that look random, the same on
// every run, pick the keys.

function pick_next_number($last_number) {
    return ($last_number * 1103515245 + 12345) % 2147483648;
}

// A table that grows key by key to 100,000, strings as its keys.
function grow_text_table($key_count) {
    $label_items = [];
    for ($key_index = 0; $key_index < $key_count; $key_index++) {
        $label_items['key ' . $key_index] = 'label ' . ($key_index * 3);
    }
    $picked_number = 7;
    $found_count = 0;
    $label_total = 0;
    for ($turn_index = 0; $turn_index < 20000; $turn_index++) {
        $picked_number = pick_next_number($picked_number);
        $label_key = 'key ' . ($picked_number % ($key_count * 2));
        $found_count += isset($label_items[$label_key]) ? 1 : 0;
        $label_total += ($label_items[$label_key] ?? 'none') === 'label ' . ($picked_number % ($key_count * 2) * 3) ? 1 : 0;
        $found_count += isset($label_items[$picked_number % $key_count]) ? 1000000 : 0;
    }
    echo count($label_items), ' ', $found_count, ' ', $label_total, ' ', $label_items['key ' . ($key_count - 1)], "\n";
    return $label_items;
}

$large_items = grow_text_table(100000);
grow_text_table(1025);
grow_text_table(129);

// Keys taken out and written again: the table stays as large, and its
// places are closed up every few thousand turns.
function change_text_keys($label_items, $key_count, $turn_count) {
    $picked_number = 11;
    $found_count = 0;
    $missing_count = 0;
    for ($turn_index = 0; $turn_index < $turn_count; $turn_index++) {
        $picked_number = pick_next_number($picked_number);
        $label_key = 'key ' . ($picked_number % $key_count);
        $found_count += isset($label_items[$label_key]) ? 1 : 0;
        unset($label_items[$label_key]);
        $missing_count += isset($label_items[$label_key]) ? 0 : 1;
        $missing_count += empty($label_items[$label_key]) ? 1 : 0;
        if ($turn_index % 3 !== 0) {
            $label_items[$label_key] = 'again ' . $turn_index;
            $found_count += $label_items[$label_key] === 'again ' . $turn_index ? 1 : 0;
        }
        $other_key = 'key ' . (($picked_number >> 8) % $key_count);
        $label_items[$other_key] ??= 'filled ' . $turn_index;
    }
    echo count($label_items), ' ', $found_count, ' ', $missing_count, "\n";
    return $label_items;
}

// The copy is changed; the table it was made from is as it was.
$changed_items = change_text_keys($large_items, 100000, 150000);
echo count($large_items), ' ', $large_items['key 5'], ' ', $large_items['key 99999'], "\n";
$changed_items = change_text_keys($changed_items, 100000, 50000);
change_text_keys(grow_text_table(3000), 3000, 60000);

// Whole numbers far from each other, some below zero, and a string or
// two among them: found, added to, taken out and written again.
function change_number_keys($key_count, $turn_count) {
    $number_items = [];
    for ($key_index = 0; $key_index < $key_count; $key_index++) {
        $number_items[$key_index * 7 - 30000] = $key_index;
    }
    $number_items['a name'] = -5;
    $picked_number = 3;
    $number_total = 0;
    $found_count = 0;
    for ($turn_index = 0; $turn_index < $turn_count; $turn_index++) {
        $picked_number = pick_next_number($picked_number);
        $number_key = ($picked_number % $key_count) * 7 - 30000;
        $found_count += isset($number_items[$number_key]) ? 1 : 0;
        $number_items[$number_key] ??= 0;
        $number_items[$number_key] += 2;
        $number_total += $number_items[$number_key];
        $other_key = (($picked_number >> 9) % $key_count) * 7 - 30000;
        unset($number_items[$other_key]);
        $found_count += isset($number_items[$other_key]) ? 1000000 : 0;
        $found_count += isset($number_items[$other_key + 1]) ? 1000000 : 0;
        if ($turn_index % 4 === 0) {
            $number_items[$other_key] = $turn_index;
        }
        $number_total += $number_items['a name'];
    }
    $number_items[] = 'last';
    echo count($number_items), ' ', $found_count, ' ', $number_total, ' ', $number_items[$key_count * 7 - 30000 - 6], "\n";
}

change_number_keys(100000, 150000);
change_number_keys(20000, 100000);
change_number_keys(2000, 30000);

// Keys of 1 to 100 bytes, each in a block of its own size.
function check_key_lengths() {
    $length_items = [];
    $key_text = '';
    for ($key_length = 1; $key_length <= 100; $key_length++) {
        $key_text .= $key_length % 10;
        for ($copy_index = 0; $copy_index < 30; $copy_index++) {
            $length_items[$key_text . ':' . $copy_index] = $key_length * 100 + $copy_index;
        }
    }
    $length_total = 0;
    $key_text = '';
    for ($key_length = 1; $key_length <= 100; $key_length++) {
        $key_text .= $key_length % 10;
        $length_total += $length_items[$key_text . ':7'];
        unset($length_items[$key_text . ':8']);
        $length_total += isset($length_items[$key_text . ':8']) ? 1000000 : 0;
        $length_total += isset($length_items[$key_text]) ? 1000000 : 0;
    }
    echo count($length_items), ' ', $length_total, ' ', $key_text, "\n";
}

check_key_lengths();

// The last elements taken out, then others added: the keys that follow
// are PHP's, and every element left is where it was.
function change_last_elements() {
    $tail_items = [];
    for ($key_index = 0; $key_index < 5000; $key_index++) {
        $tail_items['t' . $key_index] = $key_index;
        $tail_items[] = $key_index * 2;
    }
    for ($key_index = 4999; $key_index >= 1000; $key_index--) {
        unset($tail_items['t' . $key_index]);
        unset($tail_items[$key_index]);
    }
    $tail_items[] = 'next';
    $tail_items['t1000'] = 'again';
    $tail_total = 0;
    for ($key_index = 0; $key_index < 1000; $key_index++) {
        $tail_total += $tail_items['t' . $key_index] + $tail_items[$key_index];
    }
    echo count($tail_items), ' ', $tail_total, ' ', $tail_items[5000], ' ', $tail_items['t1000'], "\n";
    for ($key_index = 999; $key_index >= 0; $key_index--) {
        unset($tail_items['t' . $key_index]);
        unset($tail_items[$key_index]);
    }
    unset($tail_items[5000]);
    unset($tail_items['t1000']);
    $tail_items[] = 'first';
    echo count($tail_items), ' ', $tail_items[5001], "\n";
}

change_last_elements();

// Arrays inside a large array, each grown and read where it is.
function fill_group_items() {
    $group_items = [];
    $picked_number = 5;
    $group_total = 0;
    for ($turn_index = 0; $turn_index < 120000; $turn_index++) {
        $picked_number = pick_next_number($picked_number);
        $group_number = $picked_number % 15000;
        $item_number = ($picked_number >> 16) % 10;
        $group_items[$group_number]['total'] ??= 0;
        $group_items[$group_number]['total'] += $item_number;
        $group_items[$group_number]['last'][$item_number] = $turn_index;
        $group_total += $group_items[$group_number]['last'][$item_number] - $turn_index + $item_number;
    }
    echo count($group_items), ' ', $group_total, ' ', count($group_items[$picked_number % 15000]['last']), "\n";
}

fill_group_items();

// A string made bit by bit, through blocks of every size, and strings
// of every length up to 300 bytes kept in a list.
function grow_long_texts() {
    $long_text = '';
    $text_items = [];
    $length_total = 0;
    for ($turn_index = 0; $turn_index < 30000; $turn_index++) {
        $long_text .= $turn_index % 7;
        if ($turn_index < 300) {
            $text_items[] = $long_text;
        }
    }
    for ($text_index = 0; $text_index < 300; $text_index++) {
        $length_total += $text_items[$text_index] === '' ? 0 : 1;
        $text_items[$text_index] .= 'x';
    }
    echo $length_total, ' ', $text_items[1] === '01x' ? 'grown' : 'wrong', ' ', $text_items[9], "\n";
    echo $long_text === $long_text . '' ? 'kept' : 'lost', ' ', $text_items[40], "\n";
}

grow_long_texts();
