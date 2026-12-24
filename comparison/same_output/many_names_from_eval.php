<?php
// Many names made while the script runs: functions and constants from
// eval, variables by their names, some of them unset again. A compiled
// program keeps each kind in a map in the order of its names; with
// hundreds of names that map is more than one short list, and a name
// that is taken out leaves its place to another.
$name_count = 400;
$made_total = 0;
for ($name_index = 0; $name_index < $name_count; $name_index++) {
    $made_number = rand(0, 999999);
    // Names in no order: 7 and 400 share no factor.
    $name_number = ($name_index * 7) % $name_count;
    eval('function give_number_' . $name_number . '() { return ' . $made_number . '; } '
        . 'const KEPT_NUMBER_' . $name_number . ' = ' . $made_number . ';');
    $variable_name = 'kept_variable_' . $name_number;
    $$variable_name = $made_number;
    $made_total += $made_number;
}
$read_total = 0;
$wrong_count = 0;
for ($name_number = $name_count - 1; $name_number >= 0; $name_number--) {
    $function_name = 'give_number_' . $name_number;
    $variable_name = 'kept_variable_' . $name_number;
    $given_number = $function_name();
    if ($given_number !== constant('KEPT_NUMBER_' . $name_number)) { $wrong_count++; }
    if ($$variable_name !== $given_number) { $wrong_count++; }
    $read_total += $given_number;
}
echo $made_total == $read_total ? 'equal' : 'different', ' ', $wrong_count, "\n";
echo function_exists('give_number_399') ? 'yes' : 'no', ' ';
echo function_exists('give_number_400') ? 'yes' : 'no', ' ';
echo defined('KEPT_NUMBER_0') ? 'yes' : 'no', ' ';
echo defined('KEPT_NUMBER_400') ? 'yes' : 'no', "\n";
// Every third variable is unset, from the middle outwards; the others
// keep their values, and a name that is set again is found again.
$unset_count = 0;
for ($step_index = 0; $step_index < $name_count; $step_index++) {
    $name_number = ($name_count / 2 + ($step_index % 2 == 0 ? 1 : -1) * (int) (($step_index + 1) / 2) + $name_count) % $name_count;
    if ($name_number % 3 == 0) {
        $variable_name = 'kept_variable_' . $name_number;
        unset($$variable_name);
        $unset_count++;
    }
}
$kept_count = 0;
$wrong_count = 0;
for ($name_number = 0; $name_number < $name_count; $name_number++) {
    $variable_name = 'kept_variable_' . $name_number;
    $function_name = 'give_number_' . $name_number;
    if (isset($$variable_name)) {
        $kept_count++;
        if ($$variable_name !== $function_name()) { $wrong_count++; }
    } elseif ($name_number % 3 != 0) {
        $wrong_count++;
    }
}
echo $unset_count, ' ', $kept_count, ' ', $wrong_count, "\n";
for ($name_number = 0; $name_number < $name_count; $name_number += 6) {
    $variable_name = 'kept_variable_' . $name_number;
    $$variable_name = $name_number;
}
$set_count = 0;
for ($name_number = 0; $name_number < $name_count; $name_number++) {
    $variable_name = 'kept_variable_' . $name_number;
    if (isset($$variable_name)) { $set_count++; }
}
echo $set_count, "\n";
