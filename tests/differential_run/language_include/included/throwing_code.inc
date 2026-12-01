<?php
function fail_inside($argument_value)
{
    return 10 % $argument_value;
}
fail_inside(0);
