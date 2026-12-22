<?php
// One part of script-epic-17.php alone, in its loop of 1,000,000 turns:
// if, while, for and switch with a colon. The numbers are in dev-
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
    // if, while, for and switch with a colon.
    $colon_number = rand(0, 4);
    if ($colon_number == 0):
        $colon_total += 1;
    elseif ($colon_number < 3):
        $colon_total += 2;
    else:
        $colon_total += 3;
    endif;
    $colon_check += 1 + ($colon_number > 0) + ($colon_number > 2);
    for ($colon_index = 0; $colon_index < $colon_number; $colon_index++):
        $colon_total++;
    endfor;
    while ($colon_index > 0):
        $colon_total++;
        $colon_index--;
    endwhile;
    $colon_check += $colon_number * 2;
    switch ($colon_number):
        case 4:
            $colon_total++;
            break;
        default:
            $colon_total += 2;
    endswitch;
    $colon_check += 2 - ($colon_number == 4);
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
