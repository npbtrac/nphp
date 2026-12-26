<?php
// An array written with keys, over the array the variable held: the new
// one may take that one's block, so whatever else sees the old one, or
// reads it while the new one is made, must see what PHP gives.
function show_array($shown_items)
{
    echo '[';
    foreach ($shown_items as $item_key => $item_value) {
        echo $item_key, '=';
        // Only an array is more than every string and every number.
        if ($item_value > 'zzz') {
            show_array($item_value);
        } else {
            echo $item_value;
        }
        echo ' ';
    }
    echo "]\n";
}

// Something else holds the old array.
$first_key = 'a';
$held_arrays = [];
$last_array = [];
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $made_array = [$first_key . $turn_index => $turn_index, 'last' => $turn_index * 2];
    $last_array = $made_array;
    $held_arrays[] = $made_array;
    $made_array = [$turn_index => $first_key, 'last' => 'text' . $turn_index];
}
show_array($held_arrays);
show_array($last_array);
show_array($made_array);

// The new one reads the old one.
$chain_array = ['value' => 1, 'before' => 0];
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $chain_array = ['value' => $chain_array['value'] + 1, 'before' => $chain_array['value']];
}
show_array($chain_array);
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $chain_array = ['value' => $turn_index, 'before' => $chain_array];
}
show_array($chain_array);
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $chain_array = ['value' => count($chain_array), 'before' => 'x' . $turn_index];
}
show_array($chain_array);

// Keys that come twice, whole numbers written as strings, other sizes.
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $number_text = '1' . $turn_index;
    $mixed_array = ['name' => 1, $number_text => 2, 10 => 3, 'name' => $turn_index];
    $mixed_array[] = 'next';
    echo count($mixed_array), ' ', array_key_last($mixed_array), "\n";
    if ($turn_index % 2 === 0) {
        $mixed_array = ['one' => $turn_index];
    }
    unset($mixed_array['one']);
}
show_array($mixed_array);

// The array's own pointer starts again.
$pointed_array = ['a' => 1, 'b' => 2, 'c' => 3];
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    next($pointed_array);
    echo key($pointed_array), "\n";
    $pointed_array = ['a' => $turn_index, 'b' => 2, 'c' => 3];
    echo key($pointed_array), ' ', current($pointed_array), "\n";
}

// Elements that are strings and arrays, freed or not with the old array.
$long_text = 'a string that is long enough to have a block of its own ';
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $text_array = ['text' => $long_text . $turn_index, 'list' => $turn_index];
    $text_copy = $text_array['text'];
    $text_array = ['text' => $text_copy, 'list' => [$turn_index]];
    $text_array = ['text' => $text_array['text'], 'list' => $text_array['list']];
}
show_array($text_array);
echo $text_copy, "\n";

// A value and keys with a message: an error handler sees the old array.
function show_message($error_level, $error_message)
{
    echo $error_message, ' ', isset($GLOBALS['shown_array']) ? count($GLOBALS['shown_array']) : 'none', "\n";

    return true;
}
set_error_handler('show_message');
$shown_array = ['a' => 1, 'b' => 2];
$float_key = 1.5;
$null_key = null;
$bool_key = true;
for ($turn_index = 0; $turn_index < 2; $turn_index++) {
    $shown_array = ['a' => $missing_value, 'b' => $turn_index];
    $shown_array = [$float_key => $turn_index, 'b' => 2];
    $shown_array = [$null_key => $turn_index, 'b' => 2];
    $shown_array = [$bool_key => $turn_index, 'b' => 2];
    $shown_array = [$missing_key => $turn_index, 'b' => 2];
}
show_array($shown_array);

// In a function, over its parameter.
function remake_given($given_array, $given_number)
{
    $given_array = ['number' => $given_number, 'other' => $given_number + 1];
    $given_array = ['number' => $given_number * 2, 'other' => 0];

    return $given_array;
}
$passed_array = ['number' => 5, 'other' => 6];
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $result_array = remake_given($passed_array, $turn_index);
    echo $passed_array['number'], ' ', $result_array['number'], ' ', $result_array['other'], "\n";
}
