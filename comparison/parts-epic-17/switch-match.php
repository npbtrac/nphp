<?php
// One part of script-epic-17.php alone, in its loop of 1,000,000 turns:
// switch and match. The numbers are in dev-docs/08-benchmarks.md;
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
    // switch, with a case that falls through, and match.
    $case_number = rand(0, 6);
    switch ($case_number) {
        case 0:
            $branch_total += 1;
            break;
        case 1:
        case 2:
            $branch_total += 2;
            // It goes on into the next case.
        case 3:
            $branch_total += 3;
            break;
        default:
            $branch_total += 4;
    }
    $branch_check += $case_number == 0 ? 1 : ($case_number < 3 ? 5 : ($case_number == 3 ? 3 : 4));
    $branch_total += match ($case_number) {
        0, 1 => 10,
        2 => 20,
        3 => $case_number * 10,
        default => 40,
    };
    $branch_check += $case_number < 2 ? 10 : ($case_number > 3 ? 40 : $case_number * 10);
    $branch_total += match (true) {
        $case_number < 2 => 1,
        $case_number < 5 => 2,
        default => 3,
    };
    $branch_check += 1 + ($case_number >= 2) + ($case_number >= 5);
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
