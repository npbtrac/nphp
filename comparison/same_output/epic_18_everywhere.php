<?php
// Everything epic 18 built, in one piece of code, in the four places code
// runs: at the top of a file, in a function, in an included file (at the
// top and in a function) and in `eval` (at the top and in a function).
const EPIC_NUMBER = 18;
// An array made, written, read and counted (story 2).
$number_list = [3, 1, 2]; $number_list[] = 5; $number_list['name'] = 'text'; $number_list['inner']['deep'][] = 1.5; unset($number_list[1]); $number_list["8"] = true;
echo count($number_list), sizeof($number_list), $number_list[3], "$number_list[name] {$number_list['name']}", isset($number_list['none']) ? 'set' : 'not set', empty($number_list['inner']) ? 'empty' : 'full', $number_list['none'] ?? 'none', "\n";
echo $number_list['missing'], count((array) 'text'), $number_list ? 'yes' : 'no', "\n"; show_values($number_list);
$number_list['name'] .= 's'; $number_list[0]++; $number_list['made'] ??= 7; $number_list[3] *= 2; show_values($number_list);

// Arrays are values (story 3).
$copied_list = $number_list; $copied_list['name'] = 'copy'; $changed_list = change_given($number_list);
echo $number_list['name'], $copied_list['name'], $changed_list['name'], $number_list == $copied_list ? 'equal' : 'differs', [1, 2] === [1, 2] ? 'same' : 'differs', [1, 2] <=> [1, 3], "\n"; show_values([1, 2] + [5, 6, 7]);

// foreach, and an array's own pointer (story 4).
foreach ($number_list as $item_key => $item_value) { if ($item_key === 'inner') { continue; } $number_list[] = 1; echo $item_key, '=', $item_value, ' '; }
foreach ([[1, 2], [3, 4]] as [$first_item, $second_item]): foreach ([$first_item, $second_item] as $inner_value) { if ($inner_value === 4) { break 2; } echo $inner_value; } endforeach;
foreach (5 as $never_given) { echo 'never'; }
echo current($number_list), key($number_list), next($number_list), end($number_list), prev($number_list), reset($number_list), pos($number_list), "\n";

// Taking an array apart, and `...` (story 5).
[$left_value, , $right_value] = [1, 2, 3]; [$left_value, $right_value] = [$right_value, $left_value]; ['x' => $point_x, 'y' => [$point_y]] = ['x' => 4, 'y' => [5]]; list($listed_value) = [6];
echo $left_value, $right_value, $point_x, $point_y, $listed_value, "\n"; show_values([...[1, 2], ...['key' => 3], 4], join_rest(1, ...[2, 3]), call_user_func_array('join_rest', [4, 5]));

// Names and arrays (story 6).
$packed_list = compact('left_value', ['right_value']); $packed_list['left_value'] = 'extracted'; $packed_list['new_value'] = 'new'; echo extract($packed_list), $left_value, $new_value, extract(['left_value' => 1], EXTR_PREFIX_ALL, 'pre'), $pre_left_value, "\n";
$GLOBALS['global_count'] = ($GLOBALS['global_count'] ?? 0) + 1; $global_name = 'global_count'; $GLOBALS[$global_name] += 10; echo $GLOBALS['global_count'], isset(get_defined_vars()['packed_list']) ? 'has' : 'has not', "\n";
echo count(get_included_files()), count(get_required_files()), get_defined_functions()['user'][0], get_defined_constants(true)['user']['EPIC_NUMBER'], "\n";

function run_in_function()
{
    // An array made, written, read and counted (story 2).
    $number_list = [3, 1, 2]; $number_list[] = 5; $number_list['name'] = 'text'; $number_list['inner']['deep'][] = 1.5; unset($number_list[1]); $number_list["8"] = true;
    echo count($number_list), sizeof($number_list), $number_list[3], "$number_list[name] {$number_list['name']}", isset($number_list['none']) ? 'set' : 'not set', empty($number_list['inner']) ? 'empty' : 'full', $number_list['none'] ?? 'none', "\n";
    echo $number_list['missing'], count((array) 'text'), $number_list ? 'yes' : 'no', "\n"; show_values($number_list);
    $number_list['name'] .= 's'; $number_list[0]++; $number_list['made'] ??= 7; $number_list[3] *= 2; show_values($number_list);

    // Arrays are values (story 3).
    $copied_list = $number_list; $copied_list['name'] = 'copy'; $changed_list = change_given($number_list);
    echo $number_list['name'], $copied_list['name'], $changed_list['name'], $number_list == $copied_list ? 'equal' : 'differs', [1, 2] === [1, 2] ? 'same' : 'differs', [1, 2] <=> [1, 3], "\n"; show_values([1, 2] + [5, 6, 7]);

    // foreach, and an array's own pointer (story 4).
    foreach ($number_list as $item_key => $item_value) { if ($item_key === 'inner') { continue; } $number_list[] = 1; echo $item_key, '=', $item_value, ' '; }
    foreach ([[1, 2], [3, 4]] as [$first_item, $second_item]): foreach ([$first_item, $second_item] as $inner_value) { if ($inner_value === 4) { break 2; } echo $inner_value; } endforeach;
    foreach (5 as $never_given) { echo 'never'; }
    echo current($number_list), key($number_list), next($number_list), end($number_list), prev($number_list), reset($number_list), pos($number_list), "\n";

    // Taking an array apart, and `...` (story 5).
    [$left_value, , $right_value] = [1, 2, 3]; [$left_value, $right_value] = [$right_value, $left_value]; ['x' => $point_x, 'y' => [$point_y]] = ['x' => 4, 'y' => [5]]; list($listed_value) = [6];
    echo $left_value, $right_value, $point_x, $point_y, $listed_value, "\n"; show_values([...[1, 2], ...['key' => 3], 4], join_rest(1, ...[2, 3]), call_user_func_array('join_rest', [4, 5]));

    // Names and arrays (story 6).
    $packed_list = compact('left_value', ['right_value']); $packed_list['left_value'] = 'extracted'; $packed_list['new_value'] = 'new'; echo extract($packed_list), $left_value, $new_value, extract(['left_value' => 1], EXTR_PREFIX_ALL, 'pre'), $pre_left_value, "\n";
    $GLOBALS['global_count'] = ($GLOBALS['global_count'] ?? 0) + 1; $global_name = 'global_count'; $GLOBALS[$global_name] += 10; echo $GLOBALS['global_count'], isset(get_defined_vars()['packed_list']) ? 'has' : 'has not', "\n";
    echo count(get_included_files()), count(get_required_files()), get_defined_functions()['user'][0], get_defined_constants(true)['user']['EPIC_NUMBER'], "\n";
}
run_in_function();

include 'epic_18_part.inc';
run_in_part();

$eval_code = <<<'CODE'
// An array made, written, read and counted (story 2).
$number_list = [3, 1, 2]; $number_list[] = 5; $number_list['name'] = 'text'; $number_list['inner']['deep'][] = 1.5; unset($number_list[1]); $number_list["8"] = true;
echo count($number_list), sizeof($number_list), $number_list[3], "$number_list[name] {$number_list['name']}", isset($number_list['none']) ? 'set' : 'not set', empty($number_list['inner']) ? 'empty' : 'full', $number_list['none'] ?? 'none', "\n";
echo $number_list['missing'], count((array) 'text'), $number_list ? 'yes' : 'no', "\n"; show_values($number_list);
$number_list['name'] .= 's'; $number_list[0]++; $number_list['made'] ??= 7; $number_list[3] *= 2; show_values($number_list);

// Arrays are values (story 3).
$copied_list = $number_list; $copied_list['name'] = 'copy'; $changed_list = change_given($number_list);
echo $number_list['name'], $copied_list['name'], $changed_list['name'], $number_list == $copied_list ? 'equal' : 'differs', [1, 2] === [1, 2] ? 'same' : 'differs', [1, 2] <=> [1, 3], "\n"; show_values([1, 2] + [5, 6, 7]);

// foreach, and an array's own pointer (story 4).
foreach ($number_list as $item_key => $item_value) { if ($item_key === 'inner') { continue; } $number_list[] = 1; echo $item_key, '=', $item_value, ' '; }
foreach ([[1, 2], [3, 4]] as [$first_item, $second_item]): foreach ([$first_item, $second_item] as $inner_value) { if ($inner_value === 4) { break 2; } echo $inner_value; } endforeach;
foreach (5 as $never_given) { echo 'never'; }
echo current($number_list), key($number_list), next($number_list), end($number_list), prev($number_list), reset($number_list), pos($number_list), "\n";

// Taking an array apart, and `...` (story 5).
[$left_value, , $right_value] = [1, 2, 3]; [$left_value, $right_value] = [$right_value, $left_value]; ['x' => $point_x, 'y' => [$point_y]] = ['x' => 4, 'y' => [5]]; list($listed_value) = [6];
echo $left_value, $right_value, $point_x, $point_y, $listed_value, "\n"; show_values([...[1, 2], ...['key' => 3], 4], join_rest(1, ...[2, 3]), call_user_func_array('join_rest', [4, 5]));

// Names and arrays (story 6).
$packed_list = compact('left_value', ['right_value']); $packed_list['left_value'] = 'extracted'; $packed_list['new_value'] = 'new'; echo extract($packed_list), $left_value, $new_value, extract(['left_value' => 1], EXTR_PREFIX_ALL, 'pre'), $pre_left_value, "\n";
$GLOBALS['global_count'] = ($GLOBALS['global_count'] ?? 0) + 1; $global_name = 'global_count'; $GLOBALS[$global_name] += 10; echo $GLOBALS['global_count'], isset(get_defined_vars()['packed_list']) ? 'has' : 'has not', "\n";
echo count(get_included_files()), count(get_required_files()), get_defined_functions()['user'][0], get_defined_constants(true)['user']['EPIC_NUMBER'], "\n";
CODE;
eval($eval_code);
function run_in_eval($eval_code) { eval($eval_code); }
run_in_eval($eval_code);
echo $GLOBALS['global_count'], "\n";

function change_given($given_list) { $given_list['name'] = 'given'; return $given_list; }
function join_rest($first_value, ...$rest_items) { $joined_text = (string) $first_value; foreach ($rest_items as $rest_value) { $joined_text .= ',' . $rest_value; } return $joined_text . count(func_get_args()); }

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
