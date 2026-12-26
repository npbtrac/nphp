<?php
static $file_count = 10, $file_start = start_file('x');
$file_count++;
echo $file_count, $file_start, ' ';
if ($turn > 0) {
    global $counted;
}
$counted = ($counted ?? 100) + 1;
echo $counted, ' ', $outside, "\n";
$file_start .= '!';
if (!function_exists('keep_in_file')) {
    function keep_in_file()
    {
        static $kept = 'k';
        global $outside;
        $outside .= '.';
        return $kept .= 'e';
    }
}
