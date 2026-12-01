<?php
function increment_value(&$counter_value)
{
    $counter_value++;
}
$counter_value = 1;
increment_value($counter_value);
increment_value($counter_value);
var_dump($counter_value);
increment_value($new_value);
var_dump($new_value);
function swap_pair(&$left_value, &$right_value)
{
    $temporary_value = $left_value;
    $left_value = $right_value;
    $right_value = $temporary_value;
}
$first_value = "a";
$second_value = "b";
swap_pair($first_value, $second_value);
var_dump($first_value, $second_value);
function keep_copy($copied_value)
{
    $copied_value = "changed";
}
keep_copy($first_value);
var_dump($first_value);
function make_value()
{
    return 5;
}
increment_value(make_value());
echo "after notice\n";
increment_value(5);
