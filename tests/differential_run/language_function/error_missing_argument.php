<?php
function need_two($first_value, $second_value)
{
    return $first_value;
}
function call_through($input_value)
{
    return need_two($input_value);
}
call_through("a long string value here");
