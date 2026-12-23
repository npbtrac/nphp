<?php
// One part of script-epic-20.php alone, in its loop of 1,000,000
// turns: rounding: round, floor and ceil, and the square root. The
// numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$round_total = 0;
$round_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    // Rounding, of numbers with a fraction of eighths, and square roots.
    $eighth_count = rand(1, 800000);
    $eighth_number = $eighth_count / 8;
    $round_total += floor($eighth_number) * 8 + $eighth_count % 8;
    $round_check += $eighth_count;
    $round_total += ceil($eighth_number) - floor($eighth_number);
    $round_check += $eighth_count % 8 > 0;
    $round_total += round($eighth_number) - floor($eighth_number);
    $round_check += $eighth_count % 8 > 3;
    $cent_count = rand(1, 100000);
    if (round($cent_count / 100 + 0.001, 2) == $cent_count / 100) { $round_total++; }
    $round_check++;
    $root_number = rand(1, 30000);
    $round_total += sqrt($root_number * $root_number);
    $round_check += $root_number;
}
?>

totals
<?php
echo $round_total, ' ', $round_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
