<?php
// function_exists and is_callable of names worked out while running, as
// PHP answers them: the script's functions in any case, nphp's own,
// names that don't exist, a leading \, `::`, long names and names
// joined from a constant and a number or a string.
function add_part_0($part_value) { return $part_value; }
function add_part_1($part_value) { return $part_value + 1; }
function Mixed_Case_Name() { return 1; }
function show_answer($is_found)
{
    return $is_found ? 'y' : 'n';
}
function check_name($name_text)
{
    return show_answer(function_exists('' . $name_text)) . show_answer(is_callable('' . $name_text))
        . show_answer(function_exists($name_text)) . ' ';
}
$found_count = 0;
$answer_text = '';
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $asked_number = $turn_index % 4;
    $plain_name = 'add_part_' . $asked_number;
    $upper_name = 'ADD_PART_' . $asked_number;
    $answer_text .= show_answer(function_exists('add_part_' . $asked_number))
        . show_answer(is_callable('Add_Part_' . $asked_number))
        . show_answer(function_exists($plain_name)) . show_answer(is_callable($upper_name));
    if (function_exists('add_part_' . $asked_number)) {
        $found_count++;
    }
}
echo $answer_text, ' ', $found_count, "\n";
echo check_name('defined'), check_name('CONSTANT'), check_name('mixed_case_name'),
    check_name('MIXED_CASE_NAME'), check_name('no_such_one'), check_name('\add_part_0'),
    check_name('\\\\add_part_0'), check_name('add_part_0::x'), check_name('a::'), check_name(''),
    check_name('add_part_'), check_name('function_exists'), check_name('Is_Callable'),
    check_name('add_part_0 '), check_name('rand'), check_name('RAND'), "\n";
$long_name = 'add_part_';
for ($turn_index = 0; $turn_index < 40; $turn_index++) {
    $long_name .= '9';
}
echo check_name($long_name), check_name('a' . $long_name), "\n";
$number_name = 7;
$float_number = 1.5;
$empty_text = '';
echo show_answer(function_exists('add_part_' . $number_name)),
    show_answer(is_callable('rand' . $empty_text)),
    show_answer(function_exists('add_part_' . '1')), show_answer(is_callable('ADD_PART_' . '0')),
    show_answer(function_exists('add_part_' . $float_number)),
    show_answer(is_callable('add_part_' . true)), "\n";
