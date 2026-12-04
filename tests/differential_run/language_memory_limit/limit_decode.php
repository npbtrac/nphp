<?php
// json_decode() stops building values at memory_limit.
require __DIR__ . '/shutdown_report.inc';
ini_set('memory_limit', '8M');
$nested_text = str_repeat('[', 64) . str_repeat(']', 64);
$json_text = '[' . $nested_text . str_repeat(',' . $nested_text, 2000) . ']';
var_dump(count(json_decode('[1,2,3]')));
$decoded_value = json_decode($json_text);
echo "not reached\n";
