<?php
// The function default_values.php calls once this file is read.
function take_included($first = LATE_BASE, $second = __FILE__ === '' ? 'no' : BASE_SIZE . 'x')
{
    return "[$first $second " . func_num_args() . ']';
}
echo take_included(second: 'inside'), "\n";
