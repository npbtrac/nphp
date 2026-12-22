<?php
echo show_second_part(2), "\n";
$shown_names .= 'second';
function show_second_part($number)
{
    $path = __DIR__ . '/declaring_files_3.inc';
    $text = 'second';
    include $path;
    return $text . ' ' . 12 % $number . ' ' . count_first_part($number);
}
return 'end of the second';
