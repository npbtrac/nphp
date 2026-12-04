<?php
// unserialize() stops building values at memory_limit.
require __DIR__ . '/shutdown_report.inc';
var_dump(ini_set('memory_limit', '64M'));
$part_items = array_map(fn ($item_index) => 'i:' . $item_index . ';a:1:{i:0;i:0;}', range(0, 399999));
$payload_text = 'a:400000:{' . implode('', $part_items) . '}';
$part_items = null;
var_dump(unserialize('a:1:{i:0;i:5;}'));
$restored_items = unserialize($payload_text);
echo "not reached\n";
