<?php
// `max_execution_time` counts CPU time: `set_time_limit()` starts it again
// from now, `sleep()` doesn't count, and passing it is a fatal error with
// the whole stack trace, after which the shutdown functions still run.
register_shutdown_function(function () {
    echo "shutdown ", ini_get('max_execution_time'), "\n";
    $last_error = error_get_last();
    echo $last_error['type'], ' ', $last_error['message'], ' line ', $last_error['line'], "\n";
});

var_dump(ini_get('max_execution_time'));
var_dump(set_time_limit(2));
var_dump(ini_get('max_execution_time'));
var_dump(set_time_limit(0));
var_dump(ini_set('max_execution_time', '1'));
usleep(1200000);
echo "slept past the limit\n";

class Spinner
{
    public function spinForever(): void
    {
        $loop_count = 0;
        // One line: where the timer stops the loop is timing.
        while (true) { $loop_count++; }
    }
}

function start_spinning(): void
{
    (new Spinner())->spinForever();
}

set_time_limit(1);
start_spinning();
echo "not reached\n";
