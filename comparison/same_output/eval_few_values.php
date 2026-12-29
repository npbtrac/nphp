<?php
// Too few values, then a value of the wrong type for a function that
// call_user_func_array calls, in code from eval: the messages name the place
// in the code, which the frames have too.
function take_two($first_value, $second_value) {
    return $first_value;
}
function pass_value($given_value) {
    return eval('return take_two($given_value);');
}
function take_number(int $given_number) {
    return $given_number;
}
function end_script() {
    eval('call_user_func_array("take_number", ["no number"]);');
}
register_shutdown_function('end_script');
eval('pass_value(true);');
