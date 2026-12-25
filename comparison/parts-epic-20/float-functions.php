<?php
// One part of script-epic-20.php alone, in its loop of 1,000,000
// turns: functions on floats: exp, log, pow, fmod, hypot, fdiv and
// is_nan. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$float_total = 0;
$float_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    // Functions on floats, each undone by another.
    $power_number = rand(1, 100);
    $float_total += round(log(exp($power_number / 10)) * 10);
    $float_total += round(log10(pow(10, $power_number / 10)) * 10);
    $float_check += $power_number * 2;
    $float_total += fmod($power_number * 7.5, 7.5) + hypot($power_number * 3, $power_number * 4);
    $float_check += $power_number * 5;
    if (!is_nan(fdiv($power_number, 0)) && is_infinite(fdiv(-$power_number, 0))) { $float_total++; }
    $float_check++;
}
?>

totals
<?php
echo $float_total, ' ', $float_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
