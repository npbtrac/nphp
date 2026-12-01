<?php
function sum_three($first_value, $second_value, $third_value = 100)
{
    return $first_value + $second_value + $third_value;
}
function make_variadic(...$value_items)
{
    return $value_items;
}
var_dump(sum_three(...make_variadic(1, 2)));
var_dump(sum_three(...make_variadic(1, 2, 3)));
var_dump(sum_three(...make_variadic(third_value: 3, first_value: 1, second_value: 2)));
