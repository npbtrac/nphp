<?php
// Epic 20, story 6: functions on numbers run by nphp itself: for the
// end of the script, in the order they were given, and as the error
// handler, whose four values are too many for one and end the script.
register_shutdown_function('show_end', 1);
register_shutdown_function('max', 'a', 2, 1.5);
register_shutdown_function('min', 3);
register_shutdown_function('decbin', 5);
register_shutdown_function('abs', '-4');
register_shutdown_function('mt_srand', 5);
register_shutdown_function('show_end', 2);
register_shutdown_function('intdiv', 7.5, 2);
register_shutdown_function('show_end', 3);
function show_end($call_number) { echo 'end ', $call_number, ' ', $call_number == 2 ? mt_rand() : '', "\n"; }
set_error_handler('max');
echo $no_value, "after max\n";
restore_error_handler();
eval('set_error_handler("min"); echo $no_value, "after min\n";');
restore_error_handler();
set_error_handler('abs');
echo $no_value;
