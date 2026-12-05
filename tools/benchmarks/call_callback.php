<?php
// 1 million callbacks through call_user_func_array(), as WordPress's
// hooks run them.
function apply_filter_value($filtered_value)
{
    return $filtered_value + 1;
}

$total_value = 0;
for ($round_index = 0; $round_index < 1000000; $round_index++) {
    $total_value = call_user_func_array('apply_filter_value', [$total_value]);
}
echo $total_value, "\n";
