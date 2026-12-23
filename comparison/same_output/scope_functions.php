<?php
// compact, extract and get_defined_vars, epic 18 (#128), story 6: names
// written in the script and names worked out, every flag of extract, and
// the order get_defined_vars gives the variables in.
function collect_values($first_value, $second_value)
{
    $third_value = 'three'; $null_value = null;
    show_values(compact('first_value', 'second_value', ['third_value', ['null_value', 'no_value']], 'no_other'));
    unset($third_value);
    show_values(compact('third_value'), compact([]), compact('first_value', 'first_value'));
    $name_list = ['first_value', 'second_value', 5, null, 'this', [1.5, true]];
    show_values(compact($name_list, 7));
    show_values(get_defined_vars());
    $made_name = 'made_value'; $$made_name = 3; $number_name = '5'; $$number_name = 'five';
    show_values(compact($made_name, $number_name));
    show_keys(get_defined_vars());
}
collect_values('A', 2);

function show_keys($value_list) { foreach ($value_list as $item_key => $item_value) { echo $item_key, ','; } echo "\n"; }

function extract_values()
{
    $source_list = ['old_value' => 1, 'other_value' => 2, 'no_value' => 3, '1x' => 4, 'a b' => 5, 7 => 'seven', '' => 'empty', 'é' => 6];
    foreach ([EXTR_OVERWRITE, EXTR_SKIP, EXTR_IF_EXISTS] as $extract_flag) {
        $old_value = 'old'; $other_value = 'other';
        echo extract($source_list, $extract_flag), ' ', $old_value, ' ', $other_value, ' ', $no_value ?? 'none', "\n";
        unset($no_value, $other_value);
    }
    foreach ([EXTR_PREFIX_SAME, EXTR_PREFIX_ALL, EXTR_PREFIX_INVALID, EXTR_PREFIX_IF_EXISTS] as $extract_flag) {
        $old_value = 'old'; $other_value = 'other';
        echo extract($source_list, $extract_flag, 'new'), ' ', $old_value, ' ', $other_value, ' ', $no_value ?? 'none', "\n";
        unset($no_value, $other_value);
        show_keys(get_defined_vars());
    }
    echo extract([1, 2], EXTR_PREFIX_ALL, ''), $_0, $_1, extract([]), extract(['this' => 1], EXTR_SKIP), "\n";
}
extract_values();

function extract_numbers()
{
    extract(['whole_number' => 5, 'some_text' => 'x']); $whole_number++; echo $whole_number, $some_text, "\n";
    $kept_list = compact('whole_number', 'some_text'); show_values($kept_list);
    echo call_user_func('extract', ['whole_number' => 9]), $whole_number, "\n";
    show_keys(call_user_func('compact', 'whole_number')); show_keys(call_user_func('get_defined_vars'));
    // The array given is one of the variables it replaces.
    $source_list = ['source_list' => 'replaced', 'after_value' => 1]; echo extract($source_list), $source_list, $after_value, "\n";
}
extract_numbers();

// A loop whose number becomes a text, and one of 1,000 turns.
function turn_and_extract()
{
    $running_total = 0;
    for ($turn_index = 0; $turn_index < 1000; $turn_index++) {
        $label_text = "label $turn_index"; $number_value = $turn_index * 2;
        $packed_list = compact('label_text', 'number_value'); unset($label_text, $number_value);
        if ($turn_index === 700) { $packed_list['running_total'] = 'text'; }
        extract($packed_list); if ($running_total === 'text') { echo $label_text; $running_total = 0; }
        $running_total += $number_value;
    }
    echo ' ', $running_total, "\n";
}
turn_and_extract();

function show_nothing() { show_values(get_defined_vars()); } show_nothing();
function show_order() { $first_value = 1; for ($turn_index = 0; $turn_index < 200; $turn_index++) { $made_name = "made$turn_index"; $$made_name = $turn_index; } show_keys(get_defined_vars()); } show_order();
function use_eval() { $local_value = 1; eval('$eval_value = 2; extract(["taken_value" => 3]); echo compact("local_value")["local_value"], $taken_value, "\n"; show_values(compact("eval_value", "taken_value"));'); echo $eval_value, $taken_value, "\n"; } use_eval();

function extract_this() { extract(['this' => 1], EXTR_SKIP); extract(['this' => 1], EXTR_PREFIX_ALL, 'p'); echo $p_this; extract(['this' => 1], EXTR_IF_EXISTS); } extract_this();

// At the top of the file.
$top_value = 1; $second_list = [2];
echo extract(['top_value' => 4, 'GLOBALS' => 3, 'new_value' => 'new', 'x y' => 1]), $top_value, $new_value, "\n"; show_values(compact('second_list', 'top_value'));
$name_list = ['new_value', ['top_value']]; show_values(compact($name_list)); echo get_defined_vars()['top_value'], "\n";
extract(['top_value' => null]); show_values($top_value, compact('top_value'));
extract(['x' => 1], null, null); echo $x, extract(['x' => 2], '1'), $x, "\n";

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
