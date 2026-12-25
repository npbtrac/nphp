<?php
// call_user_func with a named value of a type that is known and refused.
function add_whole(int $some_number, int $step_number = 3): int {
    return $some_number + $step_number;
}
$turn_count = rand(3, 3);
for ($turn_index = 0; $turn_index < $turn_count; $turn_index++) {
    $random_number = rand(7, 7);
    echo call_user_func('add_whole', step_number: $random_number, some_number: 5), "\n";
}
echo call_user_func('add_whole', step_number: 'word', some_number: 1);
