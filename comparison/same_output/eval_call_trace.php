<?php
// Code from eval calls a function of the script in which an error ends the
// script: the stack trace has the call, at its place in the code, and the
// eval. So it has for a function for the end, which runs after that.
function show_count($given_list) {
    echo count($given_list), "\n";
    in_array(1, 'x');
}
function end_script() {
    echo "ended\n";
    eval('

        call_user_func("divide_number", divisor_number: 0, given_number: 7);');
}
function divide_number($given_number, $divisor_number) {
    echo $missing_variable;
    return $given_number % $divisor_number;
}
register_shutdown_function('end_script');
eval('show_count([1]);');
