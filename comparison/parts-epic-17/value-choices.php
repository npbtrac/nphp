<?php
// One part of script-epic-17.php alone, in its loop of 1,000,000 turns:
// comparing and choosing. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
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
    // Comparing and choosing.
    $first_choice = rand(0, 9);
    $second_choice = rand(0, 9);
    $choice_total += $first_choice > $second_choice ? $first_choice : $second_choice;
    $choice_total += $first_choice > $second_choice ? $second_choice : $first_choice;
    $choice_check += $first_choice + $second_choice;
    $choice_total += ($first_choice <=> $second_choice) + ($second_choice <=> $first_choice) + 1;
    $choice_check++;
    $choice_total += $first_choice ?: 10;
    $choice_check += $first_choice + 10 * ($first_choice == 0);
    $maybe_value = $second_choice > 4 ? $second_choice : null;
    $choice_total += $maybe_value ?? 3;
    $choice_check += $second_choice > 4 ? $second_choice : 3;
    if (($first_choice <> $second_choice xor $first_choice == $second_choice) and $first_choice < 10) { $choice_total++; }
    $choice_check++;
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
