<?php
// (int) in a loop of numbers: of a float (the loop's own cast, with no
// step left for the interpreter's general loop), of a whole number, of a
// string, of true and false, and of null, each turn another kind.
$whole_total = 0;
$whole_check = 0;
for ($turn_index = 0; $turn_index < 40; $turn_index++) {
    $eighths = rand(0, 8000) / 8;
    $whole_part = (int) $eighths;
    $whole_total += $whole_part + ($eighths - $whole_part >= 0 && $eighths - $whole_part < 1);
    $whole_check += $whole_part + 1;
    $kind_number = $turn_index % 5;
    if ($kind_number == 0) { $some_value = $turn_index * 2.75 - 30; }
    if ($kind_number == 1) { $some_value = $turn_index - 20; }
    if ($kind_number == 2) { $some_value = " {$turn_index}.9 pieces"; }
    if ($kind_number == 3) { $some_value = $turn_index > 20; }
    if ($kind_number == 4) { $some_value = null; }
    $cast_number = (int) $some_value;
    echo $cast_number, ' ';
    $whole_total += $cast_number * 2;
    $whole_check += (int) $some_value + $cast_number;
}
echo "\n", $whole_total == $whole_check ? 'equal' : 'different', "\n";
// Floats with no whole part to keep, and the largest whole numbers.
$float_step = 0.5;
for ($turn_index = 0; $turn_index < 8; $turn_index++) {
    $float_step = $float_step * -7.3;
    echo (int) $float_step, ' ', (int) ($float_step * 1.0e15), ' ';
}
echo "\n";
