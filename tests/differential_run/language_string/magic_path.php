<?php
var_dump(__FILE__ === __DIR__ . '/magic_path.php');
function report_location()
{
    return [__LINE__, __FUNCTION__, __FILE__ === __DIR__ . '/magic_path.php'];
}
var_dump(report_location());
echo "dir is a folder: ", strlen_like(__FILE__) > strlen_like(__DIR__) ? "yes" : "no", "\n";
function strlen_like($text_value)
{
    $length_count = 0;
    while (isset($text_value[$length_count])) {
        $length_count++;
    }
    return $length_count;
}
