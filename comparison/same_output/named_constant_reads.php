<?php
// defined() and constant() of names worked out while running, as PHP
// answers them: constants the script made, with define() on the way, by
// a variable or by a constant joined with a number or a string; names
// with a leading \, PHP's own constants, names not defined yet, values
// of every type, and the error for a constant that doesn't exist.
define('LIMIT_0', 0);
define('TEXT_VALUE', 'some text');
define('FLOAT_VALUE', 2.5);
define('TRUE_VALUE', true);
define('NULL_VALUE', null);
function show_answer($is_found)
{
    return $is_found ? 'y' : 'n';
}
function show_value($shown_value)
{
    if ($shown_value === null) { return 'null '; }
    if ($shown_value === true) { return 'true '; }
    if ($shown_value === false) { return 'false '; }
    return $shown_value . ' ';
}
$constant_total = 0;
$answer_text = '';
for ($turn_index = 0; $turn_index < 15; $turn_index++) {
    $constant_number = ($turn_index * 7) % 10;
    $constant_name = 'LIMIT_' . $constant_number;
    if (!defined($constant_name)) {
        define($constant_name, $constant_number * 10);
    }
    $constant_total = $constant_total + constant($constant_name) + LIMIT_0;
    $other_number = ($turn_index * 3) % 12;
    $answer_text .= show_answer(defined('LIMIT_' . $other_number));
    if (defined('LIMIT_' . $other_number)) {
        $constant_total = $constant_total + constant('LIMIT_' . $other_number);
    }
}
echo $constant_total, ' ', $answer_text, "\n";
$name_suffix = 'VALUE';
echo show_value(constant('TEXT_' . $name_suffix)), show_value(constant('FLOAT_' . $name_suffix)),
    show_value(constant('TRUE_' . $name_suffix)), show_value(constant('NULL_' . $name_suffix)), "\n";
$plain_name = 'TEXT_VALUE';
$slash_name = '\TEXT_VALUE';
$lower_name = 'text_value';
$own_name = 'PHP_INT_MAX';
$empty_text = '';
echo show_answer(defined($plain_name)), show_answer(defined($slash_name)),
    show_value(constant($slash_name)), show_answer(defined($lower_name)),
    show_answer(defined($own_name)), show_value(constant($own_name)),
    show_answer(defined('E_' . 'ALL')), show_value(constant('E_' . 'ALL')),
    show_answer(defined('PHP_INT_' . 'SIZE')), show_answer(defined('LIMIT_' . 99)),
    show_answer(defined($empty_text)), show_answer(defined('LIMIT_' . $empty_text)), "\n";
echo constant('LIMIT_' . 3), "\n";
$missing_name = 'NOT_DEFINED_' . 3;
echo constant($missing_name), "\n";
