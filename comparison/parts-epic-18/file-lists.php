<?php
// One part of script-epic-18.php alone, in its loop of 1,000,000 turns:
// the files the script ran, asked for by get_included_files and
// get_required_files. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$file_total = 0;
$file_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $place_number = rand(0, 1);
    $file_list = $place_number ? get_included_files() : get_required_files();
    $file_total += count($file_list) + $place_number + isset($file_list[$place_number]);
    $file_check += 2;
}
echo $file_total, ' ', $file_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
