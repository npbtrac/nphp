<?php
// A string joined from a constant string and a variable, then only
// compared with another constant string (improvement 13.3): with a
// whole number it is built on the stack, with any other value as before.

function pick_joined_value($pick_index)
{
    if ($pick_index == 0) { return 2; }
    if ($pick_index == 1) { return -2; }
    if ($pick_index == 2) { return 0; }
    if ($pick_index == 3) { return 20; }
    if ($pick_index == 4) { return '2'; }
    if ($pick_index == 5) { return 2.0; }
    if ($pick_index == 6) { return 2.5; }
    if ($pick_index == 7) { return null; }
    if ($pick_index == 8) { return true; }
    if ($pick_index == 9) { return false; }
    if ($pick_index == 10) { return PHP_INT_MAX; }
    if ($pick_index == 11) { return PHP_INT_MIN; }
    return ' 2';
}

for ($pick_index = 0; $pick_index <= 12; $pick_index++) {
    $joined_value = pick_joined_value($pick_index);
    $answer_text = $pick_index . ':';
    if ('0' . $joined_value == '02') { $answer_text = $answer_text . ' a'; }
    if ('0' . $joined_value == '2') { $answer_text = $answer_text . ' b'; }
    if ('0' . $joined_value === '02') { $answer_text = $answer_text . ' c'; }
    if ('0' . $joined_value !== '02') { $answer_text = $answer_text . ' d'; }
    if ('0' . $joined_value != '0-2') { $answer_text = $answer_text . ' e'; }
    if ('1' . $joined_value < '15') { $answer_text = $answer_text . ' f'; }
    if ('1' . $joined_value >= '1e1') { $answer_text = $answer_text . ' g'; }
    if ('' . $joined_value == '2') { $answer_text = $answer_text . ' h'; }
    if ('x' . $joined_value == 'x2') { $answer_text = $answer_text . ' i'; }
    if ('9223372036854775807' . $joined_value == '92233720368547758072') { $answer_text = $answer_text . ' j'; }
    if ('12345678901234567890123456789012345678901234567890' . $joined_value
        == '123456789012345678901234567890123456789012345678902') {
        $answer_text = $answer_text . ' k';
    }
    echo $answer_text, "\n";
}
