<?php
// `extract` into variables the function's code names, and into others.
function show_three($first_value, $second_value, $third_value)
{
    echo $first_value === null ? 'null' : $first_value, ' ';
    echo $second_value === null ? 'null' : $second_value, ' ';
    echo $third_value === null ? 'null' : $third_value, "\n";
}

function take_plain($given_items)
{
    $first_number = 5;
    $taken_count = extract($given_items);
    show_three($first_number, $second_number ?? null, $taken_count);
}

function take_skipping($given_items)
{
    $first_number = 5;
    $empty_value = null;
    $taken_count = extract($given_items, EXTR_SKIP);
    show_three($first_number, $second_number ?? null, $taken_count);
    show_three($empty_value, $third_number ?? null, 0);
}

function take_existing($given_items)
{
    $first_number = 5;
    $taken_count = extract($given_items, EXTR_IF_EXISTS);
    show_three($first_number, $second_number ?? null, $taken_count);
}

function take_prefixed($given_items)
{
    $first_number = 5;
    $taken_count = extract($given_items, EXTR_PREFIX_ALL, 'new');
    show_three($first_number, $new_first_number ?? null, $new_second_number ?? null);
    show_three($new_0 ?? null, $new_9 ?? null, $taken_count);
}

function take_invalid($given_items)
{
    $first_number = 5;
    $taken_count = extract($given_items, EXTR_PREFIX_INVALID, 'bad');
    show_three($first_number, $second_number ?? null, $taken_count);
    show_three($bad_0 ?? null, $bad_9 ?? null, $bad_two_words ?? null);
}

function take_same($given_items)
{
    $first_number = 5;
    $taken_count = extract($given_items, EXTR_PREFIX_SAME, 'old');
    show_three($first_number, $old_first_number ?? null, $second_number ?? null);
    show_three($taken_count, 0, 0);
}

function take_made($given_items, $made_name)
{
    $taken_count = extract($given_items);
    show_three($$made_name ?? null, $first_number ?? null, $taken_count);
}

function take_long($given_items)
{
    $taken_count = extract($given_items, EXTR_PREFIX_ALL, 'a_prefix_that_is_long_enough_to_pass_the_short_names_of_the_rules');
    show_three($taken_count, $a_prefix_that_is_long_enough_to_pass_the_short_names_of_the_rules_first_number ?? null, 0);
}

function take_special($given_items)
{
    $taken_count = extract($given_items, EXTR_SKIP);
    show_three($taken_count, $GLOBALS_number ?? null, 0);
}

$given_items = ['first_number' => 11, 'second_number' => 22, 7, 9 => 8, 'two words' => 33, '' => 44, 'third_number' => null];
take_plain($given_items);
take_skipping($given_items);
take_existing($given_items);
take_prefixed($given_items);
take_invalid($given_items);
take_same($given_items);
take_made($given_items, 'second_number');
take_made(['other_name' => 'made'], 'other_name');
take_long($given_items);
take_special(['GLOBALS' => 1, 'this' => 2, 'GLOBALS_number' => 3, '_thing' => 4]);
// A loop: each call starts with none of the variables of the call before.
for ($turn_number = 0; $turn_number < 4; $turn_number++) {
    take_skipping(['first_number' => $turn_number, 'second_number' => $turn_number * 2]);
    take_prefixed(['first_number' => $turn_number, 'second_number' => $turn_number * 3]);
}
// The script's own variables.
$first_number = 1;
echo extract(['first_number' => 2, 'script_number' => 3], EXTR_SKIP), ' ', $first_number, ' ', $script_number, "\n";
echo extract(['first_number' => 2, 'script_number' => 4], EXTR_PREFIX_ALL, 'top'), ' ', $top_first_number, ' ', $top_script_number, "\n";
