<?php
// One part of script-epic-17.php alone, in its loop of 1,000,000 turns:
// casts, isset, empty and unset. The numbers are in dev-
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
    // Casts, isset, empty and unset.
    $eighths = rand(0, 8000) / 8;
    $whole_part = (int) $eighths;
    $cast_total += $whole_part + ($eighths - $whole_part >= 0 && $eighths - $whole_part < 1);
    $cast_check += (int) (string) $whole_part + 1;
    $cast_total += (int) ($whole_part . ' pieces') + (float) $whole_part + (bool) $whole_part;
    $cast_check += $whole_part * 2 + ($whole_part != 0);
    $cast_number = rand(0, 3);
    unset($some_value);
    if ($cast_number > 1) { $some_value = $cast_number - 2; }
    if (isset($some_value)) { $cast_total++; }
    if (!empty($some_value)) { $cast_total++; }
    $cast_check += ($cast_number > 1) + ($cast_number > 2);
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
