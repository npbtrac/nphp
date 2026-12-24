<?php
// A float that is no number, for `int`, in a loop where the ones before
// it are whole numbers.
function make_whole($given_value): int { return $given_value; }
$whole_total = 0;
$large_float = 1e308;
for ($turn_index = 0; $turn_index < 20; $turn_index++) {
    $given_float = $turn_index * 1.0;
    if ($turn_index === 15) { $given_float = $large_float * 10 - $large_float * 10; }
    $whole_total = $whole_total + make_whole($given_float);
    echo $whole_total, ' ';
}
