<?php
// $GLOBALS read and written by key, epic 18 (#128), story 6: from a
// function, by a name written in the script and by one worked out, while a
// loop, a join or a call of the script's own code holds the same variable.
$first_number = 1; $name_text = 'x'; $number_list = [1, 2]; $dropped_value = 1;

function change_globals()
{
    echo $GLOBALS['first_number'], $GLOBALS["name_text"], "\n";
    $GLOBALS['first_number'] = 5; $GLOBALS['first_number'] += 2; $GLOBALS['first_number']++; $GLOBALS['name_text'] .= 'yz';
    $GLOBALS['made_list'] = [1]; $GLOBALS['number_list'][] = 3; $GLOBALS['number_list']['key']['inner'] = 4;
    unset($GLOBALS['dropped_value'], $GLOBALS['number_list'][0], $GLOBALS['never_given']);
    $worked_name = 'worked_out'; $GLOBALS[$worked_name] = 'd'; $GLOBALS[$worked_name] .= 'e'; echo $GLOBALS[$worked_name], "\n";
    $GLOBALS[5] = 'five'; $GLOBALS[true] = 'one'; $GLOBALS[null] = 'null'; $GLOBALS[1.5] = 'half';
    echo isset($GLOBALS['first_number']) ? 'set' : 'not set', isset($GLOBALS['no_value']) ? 'set' : 'not set', isset($GLOBALS[$worked_name]) ? 'set' : 'not set', $GLOBALS['no_value'] ?? 'none', "\n";
    echo $GLOBALS['no_first'], "|\n"; $other_name = 'no_second'; echo $GLOBALS[$other_name], "|\n";
    $GLOBALS['no_third']++; $GLOBALS['no_fourth'] .= 'a'; $GLOBALS['no_fifth']['x'] += 1;
    show_values($GLOBALS['no_third'], $GLOBALS['no_fourth'], $GLOBALS['no_fifth']);
    echo "in a string: $GLOBALS[first_number] {$GLOBALS['name_text']}\n";
    [$GLOBALS['left_part'], $GLOBALS['right_part']] = [7, 8];
    foreach ([1, 2] as $GLOBALS['turn_key'] => $GLOBALS['turn_value']) { echo $GLOBALS['turn_key'], $GLOBALS['turn_value']; }
    echo "\n";
}
change_globals();
show_values($first_number, $name_text, $number_list, $made_list, isset($dropped_value), $left_part, $right_part, $turn_key, $turn_value);
$worked_name = '5'; echo $$worked_name; $worked_name = '1'; echo $$worked_name; $worked_name = ''; echo $$worked_name; $worked_name = '1.5'; echo $$worked_name, "\n";
$copied_globals = $GLOBALS; $copied_globals['first_number'] = 'copy'; echo $first_number, isset($GLOBALS) ? 'set' : 'not set', "\n";
$found_count = 0; foreach ($GLOBALS as $global_name => $global_value) { if ($global_value === 8) { echo $global_name, ' '; } } echo "\n";

// A loop of whole numbers, whose function changes what it counts.
$loop_total = 0;
function add_number($added_number)
{
    $GLOBALS['loop_total'] += $added_number;
    if ($added_number === 500) { $GLOBALS['turn_index'] = 'text'; }
    return 1;
}
for ($turn_index = 0; $turn_index < 1000; $turn_index++) { $loop_total += add_number($turn_index); if ($turn_index === 'text') { $turn_index = 900; } }
echo $loop_total, ' ', $turn_index, "\n";

// What is read before the call, and what after.
$held_value = 1;
function change_held() { $GLOBALS['held_value'] = 100; return 1; }
function join_two($first_value, $second_value) { return $first_value . '/' . $second_value; }
echo $held_value + change_held(), "\n"; $held_value = 1; echo change_held() + $held_value, "\n";
$held_value = 1; $kept_total = 5; $kept_total += change_held() + $held_value; echo $kept_total, "\n";
$held_value = 1; $kept_total = $held_value * 2 + change_held() * $held_value; echo $kept_total, "\n";
$held_value = 1; $held_value += change_held(); echo $held_value, "\n";
$held_value = 1; echo join_two($held_value, change_held()), ' '; $held_value = 1; echo join_two(change_held(), $held_value), "\n";
$held_value = 1; echo "$held_value" . change_held() . "$held_value", "\n"; $held_value = 1; echo $held_value, change_held(), $held_value, "\n";
$held_value = 1; echo $held_value < change_held() ? 'less' : 'not less', $held_value, "\n";
$held_value = 1; $value_list = [$held_value, change_held(), $held_value]; echo $value_list[0], $value_list[2], "\n";
$held_value = [1, 2]; echo $held_value[change_held()] ?? 'none', "\n";

// `unset` of one the script reads.
function drop_held() { unset($GLOBALS['held_value']); return 1; }
$held_value = 3; drop_held(); echo isset($held_value) ? 'set' : 'not set', "\n"; echo $held_value, "|\n";
$held_value = 3; for ($turn_index = 0; $turn_index < 3; $turn_index++) { if ($turn_index == 1) { drop_held(); } echo $held_value; } echo "\n";
$held_name = 'held_value'; $held_value = 4; unset($GLOBALS[$held_name]); echo $GLOBALS[$held_name] ?? 'dropped', "\n";

// Arrays: a copy stays as it was, and a `foreach` walks the array it began with.
$copied_list = $number_list = [1, 2, 3];
function change_list() { $GLOBALS['number_list'][1] = 'x'; $local_list = $GLOBALS['number_list']; $local_list[] = 5; return count($local_list) . count($GLOBALS['number_list']); }
echo change_list(), $copied_list[1], $number_list[1], "\n";
function shorten_list() { $GLOBALS['number_list'][] = 9; unset($GLOBALS['number_list'][0]); }
foreach ($number_list as $number_value) { shorten_list(); echo $number_value; } echo count($number_list), "\n";
function move_pointer() { next($GLOBALS['number_list']); echo current($GLOBALS['number_list']), key($GLOBALS['number_list']), count($GLOBALS['number_list']), "\n"; }
move_pointer();
function nest_list() { $GLOBALS['nested_list']['a'][] = 1; $GLOBALS['nested_list']['a'][] = 2; unset($GLOBALS['nested_list']['a'][0]); echo count($GLOBALS['nested_list']['a']), isset($GLOBALS['nested_list']['a'][1]), empty($GLOBALS['nested_list']['z']), "\n"; }
nest_list();
$list_name = 'worked_list'; $GLOBALS[$list_name][] = 1; $GLOBALS[$list_name]['z']['y'] = 2; echo count($GLOBALS[$list_name]), $worked_list['z']['y'];
unset($GLOBALS[$list_name]['z']); $GLOBALS[$list_name][0]++; echo count($worked_list), $worked_list[0], $GLOBALS[$list_name][5], "\n";

// Deep calls, many turns, texts that grow.
function count_depth($call_number) { if ($call_number == 0) { return 0; } $GLOBALS['depth_total']++; $deeper_total = count_depth($call_number - 1); return $deeper_total + $GLOBALS['depth_total']; }
$depth_total = 0; echo count_depth(20), ' ', $depth_total, "\n";
$grown_text = 'a'; function grow_text() { for ($turn_index = 0; $turn_index < 1000; $turn_index++) { $GLOBALS['grown_text'] .= 'b'; } } grow_text(); echo $grown_text, "\n";
$sum_total = 0; function sum_numbers() { $all_total = 0; for ($turn_index = 0; $turn_index < 1000; $turn_index++) { $GLOBALS['sum_total'] += $turn_index; $all_total += $GLOBALS['sum_total']; } return $all_total; } echo sum_numbers(), ' ', $sum_total, "\n";
for ($turn_index = 0; $turn_index < 300; $turn_index++) { $made_name = "made_$turn_index"; $GLOBALS[$made_name] = $turn_index; }
$made_total = 0; foreach ($GLOBALS as $global_name => $global_value) { if ($global_name[0] === 'm' && $global_value === $made_total) { $made_total++; } } echo $made_total, "\n";
function change_text() { $GLOBALS['plain_text'] = 'hello'; echo $GLOBALS['plain_text'][1]; $GLOBALS['plain_text'][0] = 'J'; echo $GLOBALS['plain_text'], "\n"; } change_text();
function use_operators() { $GLOBALS['step_number'] ??= 5; $GLOBALS['step_number'] ??= 6; $GLOBALS['step_number'] *= 3; echo $GLOBALS['step_number']--, --$GLOBALS['step_number'], "\n"; } use_operators();

// In code from `eval`, and in a function it declares.
function read_inner() { return $GLOBALS['inner_text'] . $GLOBALS['outer_text']; }
function write_inner() { $GLOBALS['inner_text'] = 'W'; $GLOBALS['made_text'] = 'M'; unset($GLOBALS['outer_text']); $GLOBALS['inner_list'][] = 4; }
$outer_text = 'outer';
eval('$inner_text = "I"; $inner_list = [1]; echo read_inner(); write_inner(); echo $inner_text, $made_text, isset($outer_text) ? "set" : "unset", count($inner_list), "\n";');
echo $inner_text, count($inner_list), "\n";
function declare_deep() { eval('function run_deep() { $GLOBALS["deep_value"] = 1; return count($GLOBALS) > 5; }'); return run_deep(); }
show_values(declare_deep(), $deep_value);
function change_by_eval() { for ($turn_index = 0; $turn_index < 3; $turn_index++) { eval('$GLOBALS["pass_count"] = ($GLOBALS["pass_count"] ?? 0) + $turn_index;'); } }
$pass_count = 0; for ($pass_index = 0; $pass_index < 10; $pass_index++) { $pass_count++; change_by_eval(); if ($pass_index == 5) { eval('function change_type() { $GLOBALS["pass_count"] = "text"; }'); } if ($pass_index == 8) { change_type(); echo $pass_count; $pass_count = 1; } }
echo $pass_count, "\n";

// In an error handler, and in a function for the end, the first of which
// leaves a value for the second.
$error_count = 0; $turn_index = 0;
function count_error($error_level, $error_message) { $GLOBALS['error_count']++; $GLOBALS['turn_index'] += 1; $GLOBALS['message_list'][] = $error_message; return true; }
set_error_handler('count_error');
for (; $turn_index < 100; $turn_index++) { echo $no_variable; }
echo $error_count, ' ', $turn_index, ' ', count($message_list), "\n";
function end_first() { echo $GLOBALS['error_count'], $GLOBALS['sum_total'], "\n"; $GLOBALS['error_count'] = 'changed'; }
function end_second() { echo $GLOBALS['error_count'], "\n"; }
register_shutdown_function('end_first'); register_shutdown_function('end_second');

function show_values()
{
    foreach (func_get_args() as $given_value) { show_value($given_value); echo "\n"; }
}

function show_value($given_value)
{
    if ($given_value === null) { echo 'null'; } elseif ($given_value === true) { echo 'true'; } elseif ($given_value === false) { echo 'false'; }
    elseif ($given_value === (array) $given_value) { echo '['; foreach ($given_value as $item_key => $item_value) { show_value($item_key); echo '=>'; show_value($item_value); echo ', '; } echo ']'; }
    elseif ($given_value === (int) $given_value) { echo 'int ', $given_value; } elseif ($given_value === (float) $given_value) { echo 'float ', $given_value; } else { echo '"', $given_value, '"'; }
}
