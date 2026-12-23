<?php

// `*`, `&`, `|` and `^`: PHP looks at the right side first when it is more
// of a variable than the left one. A function keeps the sides it is
// written with, whatever a call passes it.

function print_message($error_level, $error_message, $error_file, $error_line)
{
    echo '[', $error_message, ' ', $error_line, ']';
    return true;
}
set_error_handler('print_message');

const SIDE_TEXT = '6 pears';
const SIDE_PRODUCT = 2 * SIDE_TEXT;

function multiply_local($given_value)
{
    $local_value = '3 plums';
    return $local_value * $given_value;
}
function join_bits($given_value, $other_value = 3 | SIDE_TEXT)
{
    return (5 & $given_value) . (($given_value + 1) ^ $other_value) . (SIDE_TEXT | $given_value);
}
function find_sides($given_value)
{
    return 4 * multiply_local($given_value) | join_bits($given_value) & 255;
}

$number_text = '7 figs';
for ($run_index = 0; $run_index < 3; $run_index++) {
    echo SIDE_PRODUCT, ' ', multiply_local($run_index), ' ', multiply_local($number_text), ' ';
    echo join_bits($run_index), ' ', join_bits('9 nuts', $run_index), ' ', find_sides($run_index), ' ';
    echo ($run_index + 1) * multiply_local(2), ' ', eval('return ($run_index + 2) * multiply_local($run_index);');
    echo "\n";
}
echo multiply_local([1]);
