<?php
// Two elements joined right where they are read: from lists and other
// arrays, strings and every other type, keys that are there and not, and a
// target that is one of the arrays.
function show_warning($error_level, $error_message)
{
    echo '[', $error_level, ' ', $error_message, "]\n";
    return true;
}
set_error_handler('show_warning');
$made_text = 'made';
$made_text .= '-text';
$long_text = 'a text that is longer than sixteen bytes';
$first_items = ['', 'a', 'bc', '12345678', '1234567890123456', $made_text, $long_text, "\0\xFF", 7, -3, 1.5, true, false, null];
$second_items = ['x', '', $made_text . '!', 'the other text, longer than sixteen too', 0, 'zz'];
foreach ($first_items as $first_key => $first_value) {
    foreach ($second_items as $second_key => $second_value) {
        $joined_text = $first_items[$first_key] . $second_items[$second_key];
        echo '<', $joined_text, '> <', $second_items[$second_key] . $first_items[$first_key], ">\n";
    }
}

echo "keys\n";
$gap_items = ['one', 'two', 'three', 'four'];
unset($gap_items[1]);
$name_items = ['first' => 'F', 'second' => 'S', 5 => 'five'];
$key_items = [0, 1, 2, 3, 4, -1, '0', '2', 'first', 5, 9223372036854775807];
foreach ($key_items as $left_key) {
    foreach ([0, 'second', 3] as $right_key) {
        echo $gap_items[$left_key] . $name_items[$right_key], "|\n";
        echo $name_items[$right_key] . $gap_items[$left_key], "|\n";
        echo $second_items[$left_key] . $second_items[$right_key], "|\n";
    }
}
echo $gap_items[0] . $gap_items[3], $gap_items[0] . $gap_items[1], $second_items[0] . $second_items[99], "\n";

echo "chained keys\n";
$next_items = [2, 0, 1, 'text'];
$word_items = ['w0', 'w1', 'w2'];
for ($turn_index = 0; $turn_index < 5; $turn_index++) {
    echo $next_items[$turn_index % 3] . $word_items[$next_items[$turn_index % 3]], "\n";
}

echo "targets\n";
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $changed_items = ['left' . $turn_index, 'right' . $turn_index];
    $changed_items = $changed_items[0] . $changed_items[1];
    echo $changed_items, "\n";
    $changed_items = [$made_text . $turn_index, 'end'];
    $changed_items[1] = $changed_items[0] . $changed_items[1];
    echo $changed_items[0], ' ', $changed_items[1], "\n";
    $kept_text = $changed_items[1];
    $kept_text = $changed_items[0] . $changed_items[1];
    echo $kept_text, ' ', $changed_items[1], "\n";
    $empty_items = ['', $made_text . $turn_index];
    $shared_text = $empty_items[0] . $empty_items[1];
    $shared_text .= '+';
    echo $shared_text, ' ', $empty_items[1], "\n";
}

echo "no arrays\n";
$plain_text = 'letters';
$plain_number = 5;
$plain_null = null;
for ($turn_index = 0; $turn_index < 2; $turn_index++) {
    echo $plain_text[$turn_index] . $word_items[$turn_index], $word_items[$turn_index] . $plain_text[$turn_index], "\n";
    echo $plain_number[$turn_index] . $word_items[$turn_index], "|\n";
    echo $word_items[$turn_index] . $plain_null[$turn_index], "|\n";
    echo $missing_items[$turn_index] . $word_items[$missing_key], "|\n";
}

echo "in functions\n";
function join_pair($left_items, $right_items, $left_key, $right_key)
{
    return $left_items[$left_key] . $right_items[$right_key];
}
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    echo join_pair($word_items, $gap_items, $turn_index, 3 - $turn_index), "|\n";
}
echo $first_items[5], ' ', $first_items[6], ' ', $second_items[2], "\n";
