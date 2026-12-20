<?php
// The short ways of the handlers' functions in compiled programs
// (improvement 16.2): the values they usually take, and those next to
// them that take the long way. Each line is PHP's.
function take_two($level_value, $message_text)
{
    echo "two: ", $level_value, " ", $message_text, "\n";
    return true;
}
echo set_error_handler('take_two', E_USER_NOTICE | E_USER_WARNING) === null ? "none\n" : "some\n";
echo get_error_handler(), "\n";
trigger_error('a notice', E_USER_NOTICE);
trigger_error('a warning', E_USER_WARNING);
trigger_error('a deprecation', E_USER_DEPRECATED);
echo set_error_handler('take_two', 4294967295 + 1025), "\n";
trigger_error('masked', E_USER_NOTICE);
restore_error_handler();
restore_error_handler();
restore_error_handler();
echo get_error_handler() === null ? "null\n" : "set\n";
set_error_handler('take_two');
trigger_error('an error', E_USER_ERROR);
echo "after\n";
set_error_handler('no_such_function', 7);
echo "not reached\n";
