<?php
// Floats with few digits after the point, and whole floats from 14 digits
// up to 2^64, are printed a short way; each must print as PHP prints it,
// with 14 digits at most, rounded half to even.
function show_float($float_value)
{
    echo $float_value, ' ', -$float_value, ' ', $float_value * 10, ' ', $float_value / 8, "\n";
}
show_float(0.1);
show_float(0.2);
show_float(0.1+0.2);
show_float(-123.375);
show_float(1.5);
show_float(1e-4);
show_float(0.00009999);
show_float(0.0001);
show_float(12345.6789);
show_float(99999999999999.0);
show_float(99999999999999.5);
show_float(1e14);
show_float(1e15);
show_float(3e18);
show_float(9.5e18);
show_float(1.8e19);
show_float(120000000000005.0);
show_float(120000000000015.0);
show_float(999999999999995.0);
show_float(420926995945585.06);
show_float(9223372036854775807.0);
show_float(9223372036854775808.0);
show_float(18446744073709549568.0);
show_float(18446744073709551616.0);
show_float(123456789012345.0);
show_float(100000000000000.5);
show_float(-1e15);
show_float(-0.0);
show_float(0.0);
show_float(1/3);
show_float(2/3);
show_float(7/8);
show_float(1e100);
show_float(-1e-10);
$float_value = 1.0;
for ($i = 0; $i < 40; $i++) {
    $float_value = $float_value * 3.0 + 0.125;
    echo $float_value, ' ';
}
echo "\n";
for ($i = 0; $i < 200; $i++) {
    $eighths = ($i * 7919 % 16001 - 8000) / 8;
    $tenths = ($i * 104729 % 200001 - 100000) / 10;
    echo $eighths . ',' . $tenths . ',' . (1e14 + $i * 5) . ',' . (1e18 * ($i % 9 + 1)) . ' ';
}
echo "\n";
