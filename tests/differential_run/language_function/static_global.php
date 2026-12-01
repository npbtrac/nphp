<?php
function count_call()
{
    static $call_count = 0, $first_seen;
    $call_count++;
    $first_seen ??= "first";
    return $call_count . " " . $first_seen;
}
count_call();
count_call();
var_dump(count_call());
$global_value = 1;
function read_global()
{
    global $global_value;
    return $global_value;
}
function write_global()
{
    global $global_value, $created_value;
    $global_value = 10;
    $created_value = "created";
}
var_dump(read_global());
write_global();
var_dump($global_value, $created_value, read_global());
