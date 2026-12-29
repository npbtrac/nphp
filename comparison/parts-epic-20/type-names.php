<?php
// Part of epic 20 (story 1): the names of types, and settype. Every value
// comes from rand(); the totals are counted in two ways and must agree.
$value_list = [rand(1, 9), rand(1, 9) + 0.5, 'label' . rand(1, 9), rand(0, 1) === 1, null, [rand(1, 9)]];
$name_list = ['integer', 'double', 'string', 'boolean', 'NULL', 'array'];
$debug_list = ['int', 'float', 'string', 'bool', 'null', 'array'];
$name_total = 0;
$name_check = 0;
$changed_total = 0;
$changed_check = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $type_place = rand(0, 5);
    $named_value = $value_list[$type_place];
    if (gettype($named_value) === $name_list[$type_place]) { $name_total++; }
    if (get_debug_type($named_value) === $debug_list[$type_place]) { $name_total++; }
    $name_check += 2;
    $turn_number = rand(0, 9999);
    $changed_value = $turn_number;
    settype($changed_value, 'string');
    if (is_string($changed_value)) { $changed_total++; }
    settype($changed_value, 'integer');
    $changed_total += $changed_value;
    $changed_check += $turn_number + 1;
}
echo $name_total, ' ', $name_check, "\n";
echo $changed_total, ' ', $changed_check, "\n";
