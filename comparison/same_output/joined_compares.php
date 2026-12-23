<?php
// A join that only `===` or `!==` reads, with every type of part and of
// the value it is compared with.
$same_count = 0;
for ($turn_index = 0; $turn_index < 14; $turn_index++) {
    $kind_number = $turn_index % 7;
    if ($kind_number == 0) { $part_value = $turn_index * 37 - 100; }
    if ($kind_number == 1) { $part_value = $turn_index / 4; }
    if ($kind_number == 2) { $part_value = "t{$turn_index}"; }
    if ($kind_number == 3) { $part_value = $turn_index > 6; }
    if ($kind_number == 4) { $part_value = null; }
    if ($kind_number == 5) {
        $part_value = 'long';
        for ($long_index = 0; $long_index < 6; $long_index++) { $part_value .= " $part_value"; }
    }
    if ($kind_number == 6) { $part_value = -9223372036854775807 - 1; }
    $label_text = "n{$part_value}";
    $wide_text = "$label_text:\x41\t$part_value";
    $other_value = $turn_index % 3 == 0 ? $label_text : ($turn_index % 3 == 1 ? $part_value : 'n' . $turn_index);
    if ($label_text === 'n' . $part_value) { echo 'a'; $same_count++; }
    if ('n' . $part_value === $label_text) { echo 'b'; $same_count++; }
    if ($label_text !== 'n' . $part_value) { echo 'c'; } else { $same_count++; }
    if ($wide_text === $label_text . ":A\t" . $part_value) { echo 'd'; $same_count++; }
    if ($wide_text !== "n$part_value:A\t$part_value") { echo 'e'; }
    if ($other_value === 'n' . $part_value) { echo 'f'; }
    if ($other_value !== $part_value . '') { echo 'g'; }
    if ($other_value === "$part_value") { echo 'h'; }
    if ($label_text === $part_value . $part_value) { echo 'i'; }
    if ($label_text === 'n' . $turn_index . '') { echo 'j'; }
    if ($label_text == 'n' . $part_value) { echo 'k'; }
    if ($part_value === $part_value . '') { echo 'l'; }
    $kept_text = 'n' . $part_value;
    if ($label_text === $kept_text) { echo 'm', $kept_text[1] ?? '-'; }
    echo ' ', $kind_number == 5 ? 'long' : $wide_text, "\n";
}
echo $same_count, "\n";
if ($missing_value === 'n' . $same_count) { echo 'never'; }
if ($label_text === 'n' . $missing_part) { echo 'never'; }
echo "\n";
