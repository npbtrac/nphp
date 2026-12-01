<?php
function divide_pair($left_value, $right_value)
{
    return intdiv_like($left_value, $right_value);
}
function intdiv_like($left_value, $right_value)
{
    return $left_value % $right_value;
}
function run_outer($label_text, $value_list, $flag_value)
{
    return divide_pair(10, 0);
}
run_outer("label", null, 1.0);
