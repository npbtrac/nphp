<?php
// 2 million reads of a string-keyed array inside foreach.
$value_map = [];
for ($key_index = 0; $key_index < 1000; $key_index++) {
    $value_map["key$key_index"] = $key_index;
}
$total_value = 0;
for ($round_index = 0; $round_index < 2000; $round_index++) {
    foreach ($value_map as $map_key => $map_value) {
        $total_value += $value_map[$map_key] + $map_value;
    }
}
echo $total_value, "\n";
