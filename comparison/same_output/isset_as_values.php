<?php
// `isset` of an element given as a value (`$flag = isset($list[$key])`):
// arrays with whole-number and string keys, elements that are null, keys
// that are not there, containers that are no array, and the answer used
// in a sum, a join, a call and a condition.
function show_flag($flag_value)
{
    return $flag_value === true ? 'yes' : ($flag_value === false ? 'no' : 'other');
}
$number_list = [10, null, 30, 0, '', false, [], [null]];
$named_list = ['first' => 1, 'empty' => null, 'zero' => 0, 'inner' => ['deep' => null, 'set' => 'x']];
$plain_text = 'abc';
$whole_number = 5;
$null_value = null;
for ($key_index = -1; $key_index <= 8; $key_index++) {
    $is_there = isset($number_list[$key_index]);
    echo $key_index, ':', show_flag($is_there), ' ';
}
echo "\n";
foreach (['first', 'empty', 'zero', 'inner', 'none', '0', 0, 1.5, true, null] as $tried_key) {
    $is_there = isset($named_list[$tried_key]);
    echo show_flag($is_there), ' ';
}
echo "\n";
$found_count = 0;
for ($key_index = 0; $key_index < 12; $key_index++) {
    $found_count += isset($number_list[$key_index % 9]) + 2 * isset($named_list['inner']['set']);
    $found_count += count($number_list) + isset($plain_text[$key_index]);
}
echo $found_count, "\n";
for ($key_index = -4; $key_index <= 4; $key_index++) {
    $is_there = isset($plain_text[$key_index]);
    $is_other = isset($whole_number[$key_index]);
    $is_null = isset($null_value[$key_index]);
    $is_missing = isset($never_set[$key_index]);
    echo show_flag($is_there), show_flag($is_other), show_flag($is_null), show_flag($is_missing), ' ';
}
echo "\n";
$key_text = 'in' . 'ner';
$is_deep = isset($named_list[$key_text]['deep']);
$is_set = isset($named_list[$key_text]['set']);
$is_both = isset($named_list['first'], $named_list['zero']);
$is_either = isset($named_list['first'], $named_list['empty']);
echo show_flag($is_deep), show_flag($is_set), show_flag($is_both), show_flag($is_either), "\n";
$flag_list = [];
for ($key_index = 0; $key_index < 9; $key_index++) {
    $flag_list[] = isset($number_list[$key_index]);
    $kept_flag = isset($number_list[$key_index]) ? 'set' : 'unset';
    $other_flag = !isset($number_list[$key_index]);
    echo $kept_flag, show_flag($other_flag), isset($number_list[$key_index]) . '|', ' ';
}
echo "\n", count($flag_list), show_flag($flag_list[0]), show_flag($flag_list[1]), show_flag($flag_list[8]), "\n";
// The same variable takes the answer and is the key, or the array.
$same_key = 2;
$same_key = isset($number_list[$same_key]);
echo show_flag($same_key), ' ';
$same_list = [1, 2];
$same_list = isset($same_list[1]);
echo show_flag($same_list), "\n";
// The functions that list files, called in both branches of a choice.
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $file_list = $turn_index % 2 ? get_included_files() : get_required_files();
    $file_list[] = 'added';
    echo count($file_list), isset($file_list[$turn_index]) ? 'y' : 'n', count(get_included_files()), ' ';
}
echo "\n";
// A loop whose turns are sums of whole numbers, with the answer among
// them: the same answers as in a loop that has only the test.
$turn_total = 0;
$turn_check = 0;
for ($turn_index = 0; $turn_index < 40; $turn_index++) {
    $turn_number = $turn_index * 3 % 11;
    $number_list[$turn_number] = $turn_number;
    $turn_total += isset($number_list[$turn_number]);
    $turn_total += isset($number_list['none' . $turn_number]) ? 1 : 0;
    $turn_total += isset($named_list['first']) ? 2 : 3;
    $turn_total += empty($number_list[$turn_number]) ? 0 : 1;
    unset($number_list[$turn_number]);
    $turn_total += isset($number_list[$turn_number]) ? 1 : 0;
    $turn_check += 1 + ($turn_number > 0) + $turn_number + count($number_list);
}
echo $turn_total, ' ', $turn_check, ' ', count($number_list), "\n";
$turn_total = 0;
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $turn_total += isset($named_list['inner']['set'][$turn_index]) ? 5 : 7;
}
echo $turn_total, "\n";
