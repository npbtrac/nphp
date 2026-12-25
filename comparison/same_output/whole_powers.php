<?php
// Powers of 2, squares and cubes on both sides of 64 bits, where a whole
// number becomes a float; the base and the power come from rand(), so
// neither mode works them out before the script runs.
$zero_number = rand(0, 0);
for ($power_index = 0; $power_index < 70; $power_index++) {
    $two_number = 2 + $zero_number;
    $large_number = $two_number ** $power_index;
    $minus_number = (-2 + $zero_number) ** $power_index;
    echo $power_index, ' ';
    echo $large_number, ' ', $minus_number, ' ', pow($two_number, $power_index), "\n";
}
for ($step_index = -2; $step_index < 3; $step_index++) {
    $square_base = 3037000500 + $step_index;
    $cube_base = 2097152 + $step_index;
    $minus_cube = -2097152 + $step_index;
    $two_power = 2 + $zero_number;
    $three_power = 3 + $zero_number;
    echo $square_base ** 2, ' ', $square_base ** $two_power, ' ', (-$square_base) ** $two_power, "\n";
    echo $cube_base ** 3, ' ', $cube_base ** $three_power, ' ', $minus_cube ** $three_power, "\n";
    echo (2 + $zero_number) ** $step_index, ' ', $step_index ** 2, ' ', $step_index ** 3, "\n";
}
