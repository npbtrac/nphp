<?php
// One part of script-epic-18.php alone, in 1,000,000 turns. The numbers
// are in dev-docs/08-benchmarks.md; comparison/compare_parts.py measures
// them.
$list_total = 0;
$list_check = 0;
$map_total = 0;
$map_check = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    // Two lists in one, with a value between them.
    $first_number = rand(1, 1000);
    $second_number = rand(1, 1000);
    $first_list = [$first_number, 2, 3];
    $second_list = [4, $second_number];
    $joined_list = [...$first_list, $turn_index, ...$second_list];
    $list_total += $joined_list[0] + $joined_list[5] + count($joined_list);
    $list_check += $first_number + $second_number + 6;

    // Settings over the usual ones, by their keys.
    $usual_map = ['size' => 10, 'name' => 'usual', 'level' => $first_number];
    $given_map = ['size' => $second_number, 'extra' => true];
    $setting_map = [...$usual_map, ...$given_map];
    $map_total += $setting_map['size'] + $setting_map['level'] + count($setting_map);
    $map_check += $first_number + $second_number + 4;
}
echo $list_total, ' ', $list_check, "\n";
echo $map_total, ' ', $map_check, "\n";
