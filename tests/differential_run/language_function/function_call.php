<?php
echo add_pair(1, 2), "\n";
function add_pair($left_value, $right_value)
{
    return $left_value + $right_value;
}
function greet_user($user_name = "guest", $greeting_text = "Hello")
{
    return $greeting_text . ", " . $user_name . "\n";
}
echo greet_user();
echo greet_user("Ann");
echo GREET_USER("Bob", "Hi");
function return_nothing()
{
    return;
}
var_dump(return_nothing(), __FUNCTION__);
function show_name()
{
    return __FUNCTION__;
}
var_dump(show_name());
