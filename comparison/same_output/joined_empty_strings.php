<?php
// Two empty strings joined over the string a variable holds, when that is
// an array's key '' read by foreach: its block has no room after its
// header. The string made right after it, which is next to it in memory,
// keeps the number of places that use it, so its memory is given back.
function join_over_key($key_items, $left_text, $right_text, $neighbor_start) {
    foreach ($key_items as $read_key => $read_value) {
        $neighbor_text = $neighbor_start . '=';
        $read_key = $left_text . $right_text;
        echo '[', $read_key, ']', $read_value, $neighbor_text === $neighbor_start . '=' ? ' same ' : ' other ';
    }
}
$long_start = 'a string';
for ($turn_index = 0; $turn_index < 9; $turn_index++) {
    $long_start .= $long_start;
}
$key_items = [];
$key_items[''] = rand(3, 3);
$used_before = memory_get_usage();
join_over_key($key_items, '', '', $long_start);
echo memory_get_usage() - $used_before < 2000 ? "given back\n" : "still held\n";
