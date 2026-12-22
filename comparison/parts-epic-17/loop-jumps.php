<?php
// One part of script-epic-17.php alone, in its loop of 1,000,000 turns:
// do ... while, continue, break 2, continue 2 and goto. The numbers are
// in dev-docs/08-benchmarks.md; comparison/compare_parts.py measures
// them.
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
    // do ... while, continue, break 2, continue 2 and goto.
    $do_count = rand(1, 5);
    $do_index = 0;
    do {
        $do_index++;
        if ($do_index == 2) { continue; }
        $loop_total += $do_index;
    } while ($do_index < $do_count);
    $loop_check += $do_count * ($do_count + 1) / 2 - 2 * ($do_count > 1);
    $stop_number = rand(1, 3);
    for ($outer_index = 0; $outer_index < 4; $outer_index++) {
        for ($inner_index = 0; $inner_index < 3; $inner_index++) {
            if ($inner_index == 1) { continue 2; }
            if ($outer_index == $stop_number) { break 2; }
            $loop_total++;
        }
    }
    $loop_check += $stop_number;
    $goto_count = $stop_number;
    count_again:
    $loop_total++;
    $goto_count--;
    if ($goto_count > 0) { goto count_again; }
    $loop_check += $stop_number;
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
