<?php
// Strings made again where they are, shorter or longer than the one
// before (improvement 18.2's twelfth round): a name joined with a number
// of one to five digits, kept in a variable, stored in elements, copied,
// and compared. The same output as PHP 8.5.13 in both modes.

// A label of 7 to 11 bytes: 8 bytes and 9 are blocks of two sizes.
$number_list = [7, 42, 100, 99, 5, 1000, 999, 10000, 3, 12345, 0, 98, 101, 9, 9999, 10, -5, -50, 1];
$number_count = count($number_list);
$label_items = [];
$kept_text = '';
$kept_copy = '';
$check_total = 0;
for ($turn_index = 0; $turn_index < 190; $turn_index++) {
    $label_number = $number_list[$turn_index % $number_count];
    $label_key = 'k' . $turn_index % 7;
    $label_text = 'label ' . $label_number;
    if ($turn_index % 5 === 0) {
        $kept_copy = $label_text;
    }
    $label_items[$label_key] = $label_text;
    $check_total += $label_items[$label_key] === 'label ' . $label_number;
    $check_total += $label_items[$label_key] === $label_text;
    if ($turn_index % 11 === 0) {
        $kept_text = $label_items[$label_key];
    }
    if ($turn_index % 19 === 18) {
        echo $turn_index, ' ', $label_key, ' ', $label_text, ' ', $kept_text, ' ', $kept_copy, "\n";
    }
}
echo $check_total, ' ', count($label_items), "\n";
for ($key_index = 0; $key_index < 7; $key_index++) {
    echo $key_index, ' ', $label_items['k' . $key_index], "\n";
}
echo $kept_text, ' ', $kept_copy, ' ', $label_text, ' ', $label_key, "\n";

// The variable is changed after it is stored: the element keeps what it
// was given.
$name_items = ['a' => 'first one', 'b' => 'second', 'c' => 'x'];
$name_text = '';
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $name_text = 'n' . $turn_index * $turn_index * $turn_index;
    $name_items['a'] = $name_text;
    $name_text = 'name ' . $turn_index;
    $name_items['b'] = $name_text;
    $name_text = 'p' . $turn_index % 3;
    $name_items['c'] = $name_text;
    echo $name_items['a'], ' ', $name_items['b'], ' ', $name_items['c'], ' ', $name_text, "\n";
}

// An element that shares its string with another, and one written in
// the script, are not written over.
$shared_items = ['one' => 'written', 'two' => 'written'];
$shared_text = 'made ' . count($shared_items);
$shared_items['three'] = $shared_text;
$shared_items['four'] = $shared_items['three'];
for ($turn_index = 8; $turn_index < 12; $turn_index++) {
    $shared_text = 'made ' . $turn_index;
    $shared_items['one'] = $shared_text;
    $shared_text = 'more ' . $turn_index * 1000;
    $shared_items['three'] = $shared_text;
    echo $shared_items['one'], ' ', $shared_items['two'], ' ', $shared_items['three'], ' ', $shared_items['four'], "\n";
}

// Longer, then shorter, then nothing: the number alone, and a long name.
$long_items = [];
$long_text = '';
for ($turn_index = 0; $turn_index < 10; $turn_index++) {
    $digit_number = $turn_index % 2 === 0 ? 5 : 5000;
    $long_text = '' . $digit_number;
    $long_items[0] = $long_text;
    $long_text = 'a name that is longer than the smallest blocks hold ' . $digit_number;
    $long_items[1] = $long_text;
    $long_text = 'ab' . $digit_number;
    $long_items[2] = $long_text;
    echo $long_items[0], '|', $long_items[1], '|', $long_items[2], '|', $long_text, "\n";
}

// Numbers the program knows are whole, of one to four digits and more.
$whole_items = [];
$whole_total = 0;
for ($turn_index = 0; $turn_index < 400; $turn_index++) {
    $whole_number = ($turn_index * 7919) % 1200;
    $whole_key = 'w' . $whole_number % 13;
    $whole_text = 'label ' . $whole_number;
    $whole_items[$whole_key] = $whole_text;
    $whole_total += $whole_items[$whole_key] === 'label ' . $whole_number;
    $wide_number = ($turn_index * 104729) % 120000;
    $wide_text = 'x' . $wide_number;
    $whole_items['wide'] = $wide_text;
    $whole_total += $whole_items['wide'] === 'x' . $wide_number;
    if ($turn_index % 57 === 0) {
        echo $whole_key, ' ', $whole_text, ' ', $wide_text, ' ', $whole_items['wide'], "\n";
    }
}
echo $whole_total, ' ', count($whole_items), "\n";
for ($key_index = 0; $key_index < 13; $key_index++) {
    echo $whole_items['w' . $key_index], ' ';
}
echo "\n";
