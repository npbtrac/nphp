<?php
function return_loosely($given_value): int { return $given_value; }
function call_loosely($given_value) { return add_strict($given_value, $given_value) + give_whole($given_value); }
function call_loosely_by_name($function_name, $given_value) { return $function_name($given_value . '.0', '1'); }
function draw_loosely($given_value) { return rand($given_value, $given_value . '.0'); }
function call_loosely_at_last() {
    echo describe_value(call_user_func('call_from_strict', '4')), "\n";
    echo describe_value(ini_set('max_execution_time', '0')), "\n";
    echo describe_value(function_exists(5)), "\n";
}
