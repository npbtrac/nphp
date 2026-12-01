<?php
function odd_order($optional_value = 1, $required_value)
{
    return $optional_value + $required_value;
}
var_dump(odd_order(2, 3));
