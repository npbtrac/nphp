<?php
// A whole number written first, then +, -, *, / or % and a variable, as
// PHP works it out: with whole numbers, true and false, floats, null,
// strings that are numbers or not, past the whole numbers, and by zero.
function show_typed($shown_value)
{
    if ($shown_value === (int) $shown_value) { return 'i' . $shown_value . ' '; }
    return 'f' . $shown_value . ' ';
}
function show_four($right_value)
{
    return show_typed(2 * $right_value) . show_typed(10 - $right_value)
        . show_typed(5 + $right_value) . show_typed(-3 * $right_value) . "\n";
}
echo show_four(3), show_four(-7), show_four(0), show_four(true), show_four(false), show_four(2.5),
    show_four(null), show_four('4'), show_four(' 6'), show_four('1.5'), show_four('12abc'),
    show_four(PHP_INT_MAX), show_four(PHP_INT_MIN);
function show_division($right_value)
{
    return show_typed(12 / $right_value) . show_typed(13 % $right_value) . "\n";
}
echo show_division(4), show_division(-3), show_division(true), show_division(2.0),
    show_division('8'), show_division(7);
$total_number = 0;
for ($turn_index = 0; $turn_index < 20; $turn_index++) {
    $total_number = $total_number + 2 * ($turn_index < 4) + 3 * ($turn_index % 3 == 0)
        - 100 % ($turn_index + 1);
}
echo $total_number, "\n";
$zero_value = false;
echo 1 % $zero_value, "\n";
