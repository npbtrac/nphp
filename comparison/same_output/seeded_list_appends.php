<?php
// A list filled with `rand` and `mt_rand` in a loop, after a seed and
// with none: after `mt_srand` or `srand` the numbers are PHP's own row,
// whatever the loop's turns are joined into.
function fill_list($turn_count, $low_number, $high_number)
{
    $number_list = [];
    for ($turn_index = 0; $turn_index < $turn_count; $turn_index++) {
        $number_list[] = rand($low_number, $high_number);
    }
    return $number_list;
}
mt_srand(3);
$seeded_list = [];
for ($turn_index = 0; $turn_index < 40; $turn_index++) {
    $seeded_list[] = rand(1, 100);
}
$list_total = 0;
foreach ($seeded_list as $list_number) {
    $list_total += $list_number;
}
echo count($seeded_list), ' ', $list_total, ' ', $seeded_list[0], ' ', $seeded_list[39], "\n";
srand(11);
$other_list = [];
for ($turn_index = 0; $turn_index < 25; $turn_index++) {
    $other_list[] = mt_rand(0, 9);
    $other_list[] = rand(0, 9);
}
foreach ($other_list as $list_number) {
    echo $list_number;
}
echo "\n";
mt_srand(5);
foreach (fill_list(12, -5, 5) as $list_number) {
    echo $list_number, ' ';
}
echo "\n";
// The seed set in the middle of a loop that fills a list.
$late_list = [];
for ($turn_index = 0; $turn_index < 30; $turn_index++) {
    if ($turn_index === 10) {
        mt_srand(8);
    }
    $late_list[] = rand(1, 1000);
}
echo $late_list[10], ' ', $late_list[11], ' ', $late_list[29], ' ', count($late_list), "\n";
// With no seed the numbers are in their range, and the list has them all.
$free_list = [];
mt_srand();
for ($turn_index = 0; $turn_index < 50; $turn_index++) {
    $free_list[] = rand(3, 4);
}
$free_total = 0;
foreach ($free_list as $list_number) {
    $free_total += $list_number >= 3 && $list_number <= 4 ? 1 : 0;
}
echo count($free_list), ' ', $free_total, "\n";
