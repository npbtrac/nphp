<?php

// An error handler that fails for a warning given inside a small function,
// whose body nphp copies to its calls: the stack trace shows that call.

const APPLE_TEXT = '5 apples';

function stop_message($error_level, $error_message, $error_file, $error_line)
{
    echo $error_message, "\n";
    if (defined('WARNED_ONCE')) {
        return 1 % 0;
    }
    return define('WARNED_ONCE', true);
}
set_error_handler('stop_message');

function add_apples($some_number, $more_apples = 2)
{
    $apple_count = APPLE_TEXT * $some_number;
    return $apple_count + $more_apples;
}
function add_twice($some_number)
{
    return add_apples($some_number, more_apples: 7) + $some_number;
}
function join_apples($some_text)
{
    return $some_text
        . (APPLE_TEXT + 3);
}

echo add_twice(rand(4, 4)), "\n";
echo join_apples('pears '), "\n";
