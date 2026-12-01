<?php
function count_down($remaining_count)
{
    return $remaining_count == 0 ? 0 : 1 + count_down($remaining_count - 1);
}
var_dump(count_down(100000));
function compute_factorial($input_value)
{
    return $input_value <= 1 ? 1 : $input_value * compute_factorial($input_value - 1);
}
var_dump(compute_factorial(20), compute_factorial(25));
