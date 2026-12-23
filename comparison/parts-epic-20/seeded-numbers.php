<?php
// One part of script-epic-20.php alone: a row of 1,000,000 numbers of
// mt_rand and of rand, made twice from one seed. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures
// them.
$seed_total = 0;
$seed_check = 0;
$turn_count = 1000000;
// A row of numbers made twice from one seed, which rand() gives: the
// two totals agree.
$seed_number = rand(0, 1000000);
mt_srand($seed_number);
for ($row_index = 0; $row_index < 1000000; $row_index++) { $seed_total += mt_rand(1, 1000) + rand(1, 6); }
mt_srand($seed_number);
for ($row_index = 0; $row_index < 1000000; $row_index++) { $seed_check += mt_rand(1, 1000) + rand(1, 6); }
$turn_index = $row_index;
?>

totals
<?php
echo $seed_total, ' ', $seed_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
