<?php
// $GLOBALS read and written in a function, by a name written in the script
// and by one worked out: a variable with a value, one with none, one made
// by name, an array changed where it is, and names that are no string.
function add_by_name($added_number)
{
    $GLOBALS['plain_total'] += $added_number;
    $GLOBALS['number_list'][$added_number % 3] = $added_number;
    $total_name = 'total_' . $added_number % 2;
    $GLOBALS[$total_name] += $added_number;
    $GLOBALS[$total_name . '_text'] .= $added_number . ',';
    return $GLOBALS['number_list'][$added_number % 3] + $GLOBALS[$total_name];
}
function read_missing_names($name_part)
{
    $missing_name = 'missing_' . $name_part;
    echo isset($GLOBALS[$missing_name]) ? 'set' : 'not set', ' ';
    echo $GLOBALS[$missing_name], '|';
    $GLOBALS[$missing_name] = $name_part;
    echo $GLOBALS[$missing_name], ' ', isset($GLOBALS[$missing_name]) ? 'set' : 'not set', "\n";
    $GLOBALS[$missing_name] .= '+';
    return $GLOBALS[$missing_name];
}
function change_named_array($array_name, $added_value)
{
    $GLOBALS[$array_name][] = $added_value;
    $GLOBALS[$array_name]['count'] = count($GLOBALS[$array_name]);
    $kept_copy = $GLOBALS[$array_name];
    $GLOBALS[$array_name][] = 'after';
    return count($kept_copy) . '/' . count($GLOBALS[$array_name]);
}
function use_other_names()
{
    $number_name = 5;
    $GLOBALS[$number_name] = 'five';
    $float_name = 2.5;
    $GLOBALS[$float_name] = 'half';
    $empty_name = '';
    $GLOBALS[$empty_name] = 'empty';
    $spaced_name = 'two words';
    $GLOBALS[$spaced_name] = 'spaced';
    return $GLOBALS[$number_name] . $GLOBALS['5'] . $GLOBALS[$float_name] . $GLOBALS[$empty_name] . $GLOBALS[$spaced_name];
}
function unset_named($unset_name)
{
    unset($GLOBALS[$unset_name]);
    return isset($GLOBALS[$unset_name]) ? 'still' : 'gone';
}
$plain_total = 0;
$number_list = [];
$total_0 = 0;
$total_1 = 0;
$total_0_text = '';
$total_1_text = '';
$call_total = 0;
for ($turn_index = 1; $turn_index <= 7; $turn_index++) {
    $call_total += add_by_name($turn_index);
}
echo $plain_total, ' ', $total_0, ' ', $total_1, ' ', $total_0_text, ' ', $total_1_text, ' ', $call_total, "\n";
echo count($number_list), ' ', $number_list[0], $number_list[1], $number_list[2], "\n";
echo read_missing_names('one'), ' ', $missing_one, "\n";
echo read_missing_names('one'), ' ', $missing_one, "\n";
$made_name = 'missing_two';
$$made_name = 'here';
echo read_missing_names('two'), ' ', $$made_name, "\n";
$named_list = ['first'];
echo change_named_array('named_list', 'second'), ' ', count($named_list), ' ', $named_list['count'], "\n";
echo change_named_array('new_list', 'only'), ' ', count($new_list), "\n";
echo use_other_names(), "\n";
echo unset_named('total_0'), ' ', isset($total_0) ? 'set' : 'not set', ' ', unset_named('never_there'), "\n";
echo add_by_name(2), ' ', $total_0, "\n";
$total_name = 'total_1';
$GLOBALS[$total_name] += 100;
echo $GLOBALS[$total_name], ' ', $total_1, ' ', $GLOBALS['total_' . 1], "\n";
