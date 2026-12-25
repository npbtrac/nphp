<?php
// One part of script-epic-20.php alone, in its loop of 1,000,000
// turns: numbers written in another base: dechex, hexdec, decbin,
// bindec and base_convert. The numbers are in dev-
// docs/08-benchmarks.md; comparison/compare_parts.py measures them.
$base_total = 0;
$base_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    // Numbers written in another base, and read again.
    $base_number = rand(0, 0xFFFFFF);
    $base_total += hexdec(dechex($base_number)) + bindec(decbin($base_number));
    $base_check += $base_number * 2;
    if (base_convert(dechex($base_number), 16, 8) === decoct($base_number)) { $base_total++; }
    $base_check++;
}
?>

totals
<?php
echo $base_total, ' ', $base_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
