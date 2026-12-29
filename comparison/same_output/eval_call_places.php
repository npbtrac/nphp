<?php
// The messages that name the place of a call name the one in the code from
// eval that made it, and none for a call with names call_user_func makes.
function take_number(int $given_number) {
    return $given_number;
}
function pass_value($given_value) {
    eval('
        eval("take_number(\$given_value);");');
}
function take_two($first_value, $second_value) {
    return $first_value;
}
function end_script() {
    eval('call_user_func("take_two", first_value: 1);');
}
register_shutdown_function('end_script');
pass_value('no number');
