<?php
// One part of script-epic-17.php alone, in its loop of 1,000,000 turns:
// print, <?= and a constant of the file. The numbers are in dev-
// docs/08-benchmarks.md; comparison/compare_parts.py measures them.
const PRINT_STEP = 2;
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
    // print, <?=, a constant of the file, and __FUNCTION__.
    $print_number = rand(0, 1000);
    $print_total += print $print_number;
    $print_total += PRINT_STEP * name_printer($print_number);
    $print_check += 1 + 2 * $print_number;
    ?> is <?= $print_number + PRINT_STEP ?> less two
<?php
}

function name_printer($print_number) {
    return __FUNCTION__ === 'name_printer' ? $print_number : -1;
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
