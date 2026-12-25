<?php
// What a call of one of PHP's functions gives goes to its variable after
// the error handler of its warnings, which writes the variable too.
function take_message($error_level, $error_text) { echo '<', $error_text, ' was ', $GLOBALS['given_value'], ">\n"; $GLOBALS['given_value'] = 7; return true; }
$given_value = 'nothing';
set_error_handler('take_message');
for ($turn_index = 0; $turn_index < 2; $turn_index++) {
    $given_value = ini_set("max_execution_time", null); echo $given_value, "\n";
    $given_value = defined(null) ? 1 : 2; echo $given_value, "\n";
    $given_value = rand(1.5, 1); echo $given_value, "\n";
    $function_name = "rand"; $given_value = $function_name(1, "1.5"); echo $given_value, "\n";
    $given_value = abs(null); echo $given_value, "\n";
    $function_name = "abs"; $given_value = $function_name(null); echo $given_value, "\n";
    $given_value = $function_name(num: null); echo $given_value, "\n";
    $given_value = $function_name(...[null]); echo $given_value, "\n";
    $given_value = call_user_func("abs", null); echo $given_value, "\n";
    $given_value = call_user_func_array("abs", [null]); echo $given_value, "\n";
    $given_value = max(1, abs(null)); echo $given_value, "\n";
    $given_value = function_exists(null) + 1; echo $given_value, "\n";
    $given_value = error_reporting(null); echo $given_value, "\n";
    $given_value = error_reporting("5"); echo $given_value, "\n"; error_reporting(E_ALL);
}
