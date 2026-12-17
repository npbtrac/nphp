<?php
// Code from eval that changes a parameter, then fails: the stack trace
// shows the value the parameter has now.
function end_script() {
    echo "ended\n";
}
function fail_inside($first_value, $second_value) {
    eval('$first_value = 9; $made_here = "x"; missing_function($second_value);');
}
register_shutdown_function('end_script');
fail_inside('x', 'y');
