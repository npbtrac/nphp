<?php
// One part of script-epic-17.php alone, in its loop of 1,000,000 turns:
// numbers in every written form, and the operators on numbers. The
// numbers are in dev-docs/08-benchmarks.md; comparison/compare_parts.py
// measures them.
$number_total = 0;
$number_check = 0;
$given_total = 0;
$given_check = 0;
$choice_total = 0;
$choice_check = 0;
$text_count = 0;
$text_check = 0;
$cast_total = 0;
$cast_check = 0;
$branch_total = 0;
$branch_check = 0;
$loop_total = 0;
$loop_check = 0;
$colon_total = 0;
$colon_check = 0;
$print_total = 0;
$print_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    // Numbers in every written form, and the operators on numbers. Each
    // result is worked out again with +, - and *.
    $left_bits = rand(0, 0xFFFF);
    $right_bits = rand(0b1, 1_000);
    $shift_count = rand(0, 0o17);
    $power_base = rand(-9, +9);
    $number_total = $number_total + ($left_bits << $shift_count) + ($left_bits & $right_bits) + ($left_bits | $right_bits);
    $number_check = $number_check + $left_bits * 2 ** $shift_count + $left_bits + $right_bits;
    $number_total = $number_total + ($left_bits & 0xFF) + ($left_bits >> 8) * 0x100 + ~$right_bits;
    $number_check = $number_check + $left_bits - $right_bits - 1;
    $number_total = $number_total + ($left_bits ^ $right_bits) + $power_base ** 3;
    $number_check = $number_check + $left_bits + $right_bits - 2 * ($left_bits & $right_bits) + $power_base * $power_base * $power_base;
}
?>

totals
<?php
echo $number_total, ' ', $number_check, "\n";
echo $given_total, ' ', $given_check, "\n";
echo $choice_total, ' ', $choice_check, "\n";
echo $text_count, ' ', $text_check, "\n";
echo $cast_total, ' ', $cast_check, "\n";
echo $branch_total, ' ', $branch_check, "\n";
echo $loop_total, ' ', $loop_check, "\n";
echo $colon_total, ' ', $colon_check, "\n";
echo $print_total, ' ', $print_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
exit;
