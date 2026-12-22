<?php
// One part of script-epic-17.php alone, in its loop of 1,000,000 turns:
// giving a value in every way. The numbers are in dev-
// docs/08-benchmarks.md; comparison/compare_parts.py measures them.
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
    // Giving a value in every way.
    $step_number = rand(1, 100);
    $given_first = $given_second = rand(1, 1000);
    $given_first += $step_number;
    $given_first -= 3;
    $given_second *= 2;
    $given_second %= 700;
    $given_total += $given_first + $given_second;
    $given_check += $step_number - 3 + $given_second + ($given_first - $step_number + 3);
    $given_total += ++$step_number;
    $given_total += --$given_second;
    $given_check += $step_number + $given_second;
    $given_bits = $step_number;
    $given_bits <<= 2;
    $given_bits |= 1;
    $given_total += $given_bits;
    $given_check += $step_number * 4 + 1;
    $given_text = 'g';
    $given_text .= $step_number;
    $given_text .= '-';
    if ($given_text === 'g' . $step_number . '-') { $given_total++; }
    $given_check++;
    $given_empty = null;
    $given_empty ??= $step_number;
    $given_total += $given_empty;
    $given_check += $step_number;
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
