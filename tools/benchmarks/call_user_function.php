<?php
// 2 million calls of a user function with two parameters.
function add_pair($left_value, $right_value)
{
    return $left_value + $right_value;
}

$total_value = 0;
for ($round_index = 0; $round_index < 2000000; $round_index++) {
    $total_value = add_pair($total_value, $round_index);
}
echo $total_value, "\n";
