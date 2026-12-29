<?php
// Part of epic 20 (story 2): sscanf, as a list and into variables. Each
// turn reads numbers rand() gives; the totals are counted in two ways
// and must agree.
$scan_total = 0;
$scan_check = 0;
$read_total = 0;
for ($turn_index = 0; $turn_index < 500000; $turn_index++) {
    $first_number = rand(1, 9999);
    $last_number = rand(1, 99);
    $scanned_text = "$first_number items-$last_number";
    $read_total += sscanf($scanned_text, '%d %[a-z]-%d', $read_first, $read_name, $read_last);
    $scan_total += $read_first + $read_last;
    $scan_check += $first_number + $last_number;
    $part_list = sscanf($scanned_text, '%d %s');
    $scan_total += $part_list[0];
    $scan_check += $first_number;
}
echo $scan_total, ' ', $scan_check, "\n";
echo $read_total, ' ', $turn_index * 3, "\n";
