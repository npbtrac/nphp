<?php
// Epic 16, story 6: the time limit, as `php -n` has it:
// max_execution_time, set_time_limit, and PHP's fatal error for a loop
// that passes the limit, after which the functions for the end run. The
// script works for one second.
function show_end() {
    echo "end runs\n";
}
function count_turns($turn_count) {
    $turn_index = 0;
    while ($turn_index < $turn_count) {
        $turn_index++;
    }
    return $turn_index;
}
echo ini_get('max_execution_time'), "\n";
echo set_time_limit(5), ' ', ini_get('max_execution_time'), "\n";
echo set_time_limit('7'), ' ', ini_get('max_execution_time'), "\n";
echo ini_set('max_execution_time', '0'), ' ', ini_get('max_execution_time'), "\n";
echo set_time_limit(false), ' ', ini_get('max_execution_time'), "\n";
echo ini_set('max_execution_time', '-3'), ' ', ini_get('max_execution_time'), "\n";
echo ini_alter('max_execution_time', ' 12 seconds'), ' ', ini_get('max_execution_time'), "\n";
ini_restore('max_execution_time');
echo ini_get('max_execution_time'), "\n";
// Under a limit, work that ends in time ends as it would with none.
set_time_limit(20);
echo count_turns(100000), "\n";
register_shutdown_function('show_end');
set_time_limit(1);
$loop_count = 0;
while ($loop_count >= 0) {
    $loop_count++;
}
echo "not reached\n";
