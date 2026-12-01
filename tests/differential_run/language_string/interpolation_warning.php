<?php
$list_value = [1, 2];
echo "list: $list_value\n";
echo "missing: $missing_value|\n";
$key_map = ['a' => 1];
echo "missing key: $key_map[b]|\n";
$float_value = 0.1 + 0.2;
$bool_value = false;
echo "float $float_value, bool [$bool_value], null [", null, "]\n";
$counter_value = 1;
echo "before {$counter_value} after ", $counter_value++, " and {$counter_value}\n";
