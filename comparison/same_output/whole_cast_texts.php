<?php
// (int) of a string made from a value: the value itself when it is a whole
// number, PHP's rules for every other type.
$text_total = 0;
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $kind_number = $turn_index % 6;
    if ($kind_number == 0) { $some_value = $turn_index * 1000 - 5000; }
    if ($kind_number == 1) { $some_value = $turn_index / 4; }
    if ($kind_number == 2) { $some_value = "12e{$turn_index}"; }
    if ($kind_number == 3) { $some_value = $turn_index > 6; }
    if ($kind_number == 4) { $some_value = null; }
    if ($kind_number == 5) { $some_value = 9223372036854775807 - $turn_index; }
    echo (int) (string) $some_value, ' ';
    echo (int) ($some_value . ' pieces'), ' ';
    echo (int) ($some_value . ''), ' ';
    echo (int) ($some_value . '5'), ' ';
    echo (int) ($some_value . 'e2'), ' ';
    echo (int) ($some_value . 'E1'), ' ';
    echo (int) ($some_value . '.5'), ' ';
    echo (int) ($some_value . '-1'), ' ';
    echo (int) "$some_value pieces", ' ';
    echo (int) "{$some_value}e1", ' ';
    echo (int) "{$some_value}" . '7', ' ';
    echo (int) ($some_value . ' of ' . $turn_index), ' ';
    echo (int) ($some_value . $turn_index . ' x'), ' ';
    $kept_text = (string) $some_value;
    echo (int) $kept_text, '/', $kept_text, ' ';
    $joined_text = $some_value . ' kept';
    echo (int) $joined_text, '/', $joined_text, ' ';
    $text_total += (int) (string) $turn_index + (int) ($turn_index . ' pieces');
    echo "\n";
}
echo $text_total, "\n";
echo (int) (string) $missing_value, (int) ($missing_value . ' pieces'), "\n";
