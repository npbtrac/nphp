<?php
// A variable with no value yet, stored in an array by a called function: each
// call warns, and stores null.

function keep_next($some_number)
{
    $some_list = [1];
    $some_list[] = $missing_value;
    $missing_value = $some_number + 1;

    return $some_list[1];
}

function keep_first($some_number)
{
    $some_list = [$some_number];
    $some_list[0] = $missing_value;

    return count($some_list);
}

function keep_given($some_list)
{
    $some_list[] = $missing_value;

    return count($some_list);
}

for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $first_result = keep_next($turn_index);
    echo $first_result === null ? "null" : $first_result, "\n";
    $second_result = keep_first($turn_index);
    echo $second_result, "\n";
    $third_result = keep_given([$turn_index, 5]);
    echo $third_result, "\n";
}
