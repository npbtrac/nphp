<?php
// An array written in the script, given again and again to the variable
// that holds the one made before, when one of its elements gives a
// message: a handler that reads the variable then must see the old array,
// whole, as the new one is only given to it at the end.
function show_kept($shown_text)
{
    echo $shown_text, ' | ';
    if (!isset($GLOBALS['kept_array'])) {
        echo "no value\n";
        return;
    }
    foreach ($GLOBALS['kept_array'] as $item_key => $item_value) {
        // Only an array is more than every string and every number.
        echo $item_key, '=', $item_value > 'zzz' ? 'array of ' . count($item_value) : $item_value ?? 'null', ' ';
    }
    echo "\n";
}
function show_warning($error_level, $error_message)
{
    show_kept($error_message);

    return true;
}
function warn_first($given_number)
{
    trigger_error('called with ' . $given_number, E_USER_WARNING);

    return $given_number;
}
set_error_handler('show_warning');
$source_list = [1, 2];
$source_text = 'x5';
$null_value = null;
$float_key = 1.5;
$kept_array = ['start'];

// Variables that never have a value: first, last, between, many.
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $kept_array = [$turn_index, $never_set, 1];
    show_kept('one');
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $kept_array = [$never_set, $turn_index, $never_made];
    show_kept('two');
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $kept_array = [$turn_index, $never_set, $never_set, $never_set];
    show_kept('the same');
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $kept_array = [$kept_array, $never_set];
    show_kept('with itself');
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $kept_array = ['name' => 'n' . $turn_index, 5 => $never_set, 'last' => $turn_index];
    show_kept('with keys');
}

// One that has a value on some turns.
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    if ($turn_index === 2) {
        $late_value = 'late';
    }
    $kept_array = [$turn_index, $late_value];
    show_kept('late');
}
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    if ($turn_index % 2 === 1) {
        unset($late_value);
    }
    $kept_array = ['first' => $turn_index, 'second' => $late_value];
    show_kept('gone');
    $late_value = 'text ' . $turn_index;
}

// Values that are worked out with a message.
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $kept_array = [$turn_index, 'a' . $source_list, 1];
    show_kept('joined');
    $kept_array = [$turn_index, (string) $source_list, $never_set];
    show_kept('cast');
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $kept_array = [$turn_index, $source_list[5 + $turn_index], $source_list['missing']];
    show_kept('missing keys');
    $kept_array = [$null_value[$turn_index], $turn_index[0], $turn_index];
    show_kept('no array');
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $kept_array = [$turn_index, warn_first($turn_index), $never_set];
    show_kept('call');
    $kept_array = [$turn_index, $never_set + $turn_index, $never_made];
    show_kept('sum');
    $kept_array = [$turn_index, [$turn_index, $never_set], 1];
    show_kept('inner');
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $kept_array = [$turn_index, ${'never' . $turn_index}, 1];
    show_kept('by name');
    $kept_array = [...$source_list, $never_set, $turn_index];
    show_kept('spread');
    $kept_array = [$never_set ?? 'default', @$never_set, $turn_index];
    show_kept('quiet');
}

// Keys that give a message, written in the script and worked out.
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $kept_array = [1.5 => $turn_index, 'last' => $turn_index];
    show_kept('float key');
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $kept_array = [null => $turn_index, 'last' => $turn_index];
    show_kept('null key');
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $made_key = 'k' . $turn_index;
    $kept_array = [$made_key => $turn_index, 2.5 => $turn_index, 'last' => $turn_index];
    show_kept('float key after another');
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $made_key = 'k' . $turn_index;
    $kept_array = [$made_key => $turn_index, $float_key => $turn_index, 'last' => $never_set];
    show_kept('float variable');
    $kept_array = [$made_key => $turn_index, $null_value => $turn_index, 'last' => $turn_index];
    show_kept('null variable');
    $kept_array = ['last' => $turn_index, $made_key => $turn_index, $turn_index];
    show_kept('no key after one');
    $kept_array = ['last' => $turn_index, '922337203685477580' . $turn_index => $turn_index, $turn_index];
    show_kept('no key after a large one');
}

// The handler changes the variable, and gives others a value or takes it.
function change_kept($error_level, $error_message)
{
    $GLOBALS['kept_array'][] = 'added';
    echo $error_message, ' ', count($GLOBALS['kept_array']), "\n";
    $GLOBALS['other_value'] = 'given';
    unset($GLOBALS['short_value']);

    return true;
}
set_error_handler('change_kept');
$other_value = 'first';
$kept_array = [];
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $short_value = $turn_index;
    $kept_array = [$turn_index, $never_set, $short_value, $other_value];
    show_kept('changed');
}

// The handler keeps the old array.
$held_arrays = [];
function hold_kept($error_level, $error_message)
{
    $GLOBALS['held_arrays'][] = $GLOBALS['kept_array'];

    return true;
}
set_error_handler('hold_kept');
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $kept_array = ['turn' => $turn_index, 'value' => $never_set];
    $kept_array = [$turn_index, $never_set];
}
foreach ($held_arrays as $held_array) {
    echo count($held_array), ' ', $held_array['turn'] ?? $held_array[0], "\n";
}

// An error half way: a function for the end sees the old array too. There
// is no key after the last one.
register_shutdown_function(function () {
    show_kept('end');
});
set_error_handler('show_warning');
$last_key = PHP_INT_MAX - 2;
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $last_key++;
    $kept_array = ['first' => 'f' . $turn_index, $last_key => $turn_index, $turn_index];
    show_kept('last key');
}
