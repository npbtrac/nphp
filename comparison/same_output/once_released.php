<?php
// Code outside loops and functions: values let go of, and warnings, go
// through routines all of it shares.
function note_warning($error_level, $error_text)
{
    global $warning_count;
    $warning_count = $warning_count + 1;
    echo "[$warning_count: $error_text]\n";
    if ($warning_count === 5) {
        echo $error_text . " ends the script\n";
        exit(3);
    }
    return true;
}

set_error_handler('note_warning');
$warning_count = 0;
$first_text = 'a' . rand(1, 1);
$linked_text = &$first_text;
$number_list = [rand(2, 2), 'two' . $first_text, 2.5];
$other_list = $number_list;
$other_list[] = $first_text;
$result_value = $first_text . 'b';
$result_value = $number_list;
$result_value = 1.5 + $number_list[0];
$result_value = $other_list;
$result_value = $number_list[0] * 3;
echo $result_value, ' ', $linked_text, "\n";
eval('$result_value = $linked_text . "c"; $first_text = 1.25;');
echo $result_value, ' ', $linked_text + 1, "\n";
$step_value = 'az';
$step_value++;
$step_copy = $step_value++;
echo $step_value, ' ', $step_copy, "\n";
$step_value = 1.5;
--$step_value;
echo $step_value, "\n";
$step_value = 9223372036854775807;
$step_value++;
echo $step_value, ' ', rand(5, 5) + rand(-3, -3), ' ', rand(7, 7), "\n";
$step_value = null;
$step_value++;
echo $step_value, "\n";
$sum_value = '5 apples' + rand(1, 1);
echo $sum_value, "\n";
$sum_value = $number_list[9] . 'none';
echo $sum_value, "\n";
$sum_value = $missing_name . 'x';
echo $sum_value, "\n";
$sum_value = 2.5 + '3 pears';
echo $sum_value, "\n";
$sum_value = [1, 2, $number_list['key']];
echo "not reached\n";
