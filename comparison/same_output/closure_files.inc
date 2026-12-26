<?php
$in_file = function ($text) use ($turn) {
    static $calls = 0;
    return $text . $turn . ++$calls . (__LINE__) . ' ';
};
if (!function_exists('make_in_file')) {
    function make_in_file($start)
    {
        return fn($number) => $start + $number;
    }
}
return $in_file;
