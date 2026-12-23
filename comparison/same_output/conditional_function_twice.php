<?php
// A function declared inside a function that runs twice (epic 19, story
// 6): PHP's error, with where the first is, and the calls that run.
function declare_helper($run_number) {
    echo 'run ', $run_number, "\n";
    if ($run_number) {
        function help_it($helped_value) { return $helped_value . '!'; }
    }
    return help_it($run_number);
}
function call_twice($first_run, $second_run) {
    echo declare_helper($first_run), "\n";
    echo declare_helper($second_run), "\n";
}
call_twice(rand(1, 1), 2);
echo 'never printed';
