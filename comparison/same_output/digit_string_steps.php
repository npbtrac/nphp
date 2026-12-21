<?php
// Arithmetic on strings of digits and on floats with a string goes a
// short way when the string is a plain number; every other string, and
// every result too large for an integer, goes the way PHP's rules say.
function pick_operand($operand_index)
{
    if ($operand_index == 0) { return '007'; }
    if ($operand_index == 1) { return '  -12'; }
    if ($operand_index == 2) { return '12abc'; }
    if ($operand_index == 3) { return ' 12'; }
    if ($operand_index == 4) { return '12 '; }
    if ($operand_index == 5) { return '1e3'; }
    if ($operand_index == 6) { return '-5'; }
    if ($operand_index == 7) { return '+5'; }
    if ($operand_index == 8) { return '.5'; }
    if ($operand_index == 9) { return '5.'; }
    if ($operand_index == 10) { return '0x1A'; }
    if ($operand_index == 11) { return '123456789012345678'; }
    if ($operand_index == 12) { return '1234567890123456789'; }
    if ($operand_index == 13) { return '9223372036854775807'; }
    if ($operand_index == 14) { return '9223372036854775808'; }
    if ($operand_index == 15) { return '-9223372036854775808'; }
    if ($operand_index == 16) { return '-9223372036854775809'; }
    if ($operand_index == 17) { return '00000000000000000000001'; }
    if ($operand_index == 18) { return "\t7.25"; }
    if ($operand_index == 19) { return '1.5e3'; }
    if ($operand_index == 20) { return 3; }
    if ($operand_index == 21) { return -7; }
    if ($operand_index == 22) { return 2.5; }
    if ($operand_index == 23) { return -0.5; }
    if ($operand_index == 24) { return PHP_INT_MAX; }
    if ($operand_index == 25) { return PHP_INT_MIN; }
    if ($operand_index == 26) { return true; }
    if ($operand_index == 27) { return false; }
    if ($operand_index == 28) { return null; }
    if ($operand_index == 29) { return '0'; }
    return 1;
}

function show_typed($shown_value)
{
    if ($shown_value === (int) $shown_value) { return 'i' . $shown_value . ' '; }
    return 'f' . $shown_value . ' ';
}

// Whether `/` and `%` can take this right side: neither 0 nor a string
// that counts as 0.
function is_divisor($right_value)
{
    return $right_value + 0 != 0;
}

$operand_count = 30;
for ($left_index = 0; $left_index < $operand_count; $left_index++) {
    $result_text = '';
    for ($right_index = 0; $right_index < $operand_count; $right_index++) {
        $left_value = pick_operand($left_index);
        $right_value = pick_operand($right_index);
        $result_text .= show_typed($left_value + $right_value);
        $result_text .= show_typed($left_value - $right_value);
        $result_text .= show_typed($left_value * $right_value);
        if (@is_divisor($right_value)) {
            $result_text .= show_typed($left_value / $right_value);
            if ($right_value + 0 >= 1 || $right_value + 0 <= -1) {
                $result_text .= show_typed($left_value % $right_value);
            }
        }
        $result_text .= '|';
    }
    echo $left_index, ': ', $result_text, "\n";
}
$float_sum = 0.25;
for ($i = 0; $i < 20; $i++) {
    $float_sum = $float_sum + (string) ($i * 37 - 100);
    $float_sum = $float_sum - '3.5';
    $float_sum = '7' + $float_sum;
}
echo $float_sum, "\n";
