<?php
// Two elements read one after the other and joined, added, or added and
// compared, in one step of the interpreter: with other keys, arrays and
// values on the way, which take the reads one by one.
function make_long(int $byte_count): string {
    return str_repeat('0123456789', $byte_count);
}

$short_items = ['', '42', 'hello', "a\0b", 'sixteen letters!', 7, -5, 123456789012];
$long_items = ['', make_long(2), make_long(9), 'x', 'eleven byte', 1.5, true, null];
$number_items = [0, 1, -1, 9223372036854775807, -9223372036854775807 - 1, 5, 2, 3];
$other_items = [1, '2', 2.5, true, null, 5, 6, 9223372036854775807];
$named_items = ['a' => 'first', 'b' => 'second', 3 => 'third', 4 => 11, 5 => 12];
$total_length = 0;
$last_text = '';
for ($turn_index = 0; $turn_index < 64; $turn_index++) {
    $first_index = $turn_index % 8;
    $second_index = $turn_index >> 3;
    // Joined.
    $joined_text = $short_items[$first_index] . $short_items[$second_index];
    echo $joined_text, '|', $short_items[$first_index] . $long_items[$second_index], '|';
    echo strlen($long_items[$first_index] . $long_items[$second_index]), ' ';
    if (ctype_alpha($short_items[$second_index] . $short_items[$first_index])) {
        echo 'letters ';
    }
    // The string joined before stays as it was.
    if ($turn_index % 9 === 0) {
        $last_text = $joined_text;
    }
    // Joined into the variable that is read.
    $changed_text = $short_items;
    $changed_text[0] = $joined_text;
    $changed_text = $changed_text[0] . $changed_text[$second_index];
    $total_length += strlen($changed_text);
    // Added, with sums that are floats.
    $sum_value = $number_items[$first_index] + $number_items[$second_index];
    echo $sum_value, ' ', $number_items[$first_index] + $other_items[$second_index], ' ';
    // Added and compared.
    if ($number_items[$first_index] + $number_items[$second_index] === 0) {
        echo 'zero ';
    }
    if ($number_items[$first_index] + $other_items[$second_index] > 5) {
        echo 'more ';
    }
    if ($first_index > 0 && $number_items[$second_index] + $number_items[$first_index] !== 4) {
        echo 'not four ';
    }
    while ($number_items[$first_index] + $number_items[$second_index] < 3 && $second_index < 7) {
        $second_index++;
    }
    echo $second_index, "\n";
}
echo $last_text, ' ', $total_length, "\n";

// Keys that aren't there, other keys, and what is no array.
$key_items = [3, 'a', 9, -1, 'b', 4, 5, null];
$text_value = 'letters';
foreach ($key_items as $key_index => $first_key) {
    $second_key = $key_items[7 - $key_index] ?? 4;
    echo $named_items[$first_key] . $named_items[$second_key], "\n";
    echo $number_items[$key_index] + $number_items[$key_index + 1], "\n";
    echo $text_value[$key_index] . $text_value[1], "\n";
    if ($key_index > 3 && $number_items[$key_index] + $number_items[$key_index * 2] > 3) {
        echo "above three\n";
    }
}

// Arrays in lists, strings held elsewhere, and an error half way.
$list_items = [['x'], '6', 'z'];
function join_items(array $given_items, int $first_index, int $second_index): string {
    for ($turn_index = 0; $turn_index < 2; $turn_index++) {
        $joined_text = $given_items[$first_index] . $given_items[$second_index];
        $kept_items[] = $joined_text;
    }
    return implode(',', $kept_items);
}
echo join_items($list_items, 1, 2), ' ', join_items($list_items, 2, 2), "\n";
echo join_items($list_items, 1, 0), "\n";
$count_items = ['4', 6, ['x']];
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    echo $number_items[$turn_index] + $count_items[$turn_index], "\n";
}
