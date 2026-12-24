<?php
// call_user_func with values by name, of a function that only some runs
// declare or that has a body in each branch (epic 19): nothing but the run
// says which body it calls. nphp must print exactly what PHP 8.5.13
// prints, in both modes.
if (rand(1, 1) == 1) {
    function pick_step($size, $step = 3) { return "one $size $step;"; }
} else {
    function pick_step($size, $step = 4) { return "two $size $step;"; }
}
function add_step($size, $step = 3) { return $size + $step; }
for ($turn_index = 0; $turn_index < 20; $turn_index++) {
    echo call_user_func('pick_step', step: $turn_index, size: 2), ' ';
    echo call_user_func('PICK_step', size: $turn_index), ' ';
    echo call_user_func('add_step', step: $turn_index, size: 2), ' ';
    if ($turn_index == 12) {
        function late_step($size, $step = 5) { return "late $size $step;"; }
    }
    echo is_callable('late_step') ? call_user_func('late_step', size: $turn_index) : 'none', "\n";
}
if (rand(1, 1) == 2) {
    function never_there($size) { return 'never ' . $size; }
}
echo call_user_func('never_there', size: 5);
