<?php
$list = [1, 2, 3]; foreach ($list as &$value) { $value *= 2; } echo implode_list($list), "\n";
foreach ($list as $value) { } echo implode_list($list), "\n"; unset($value);
function implode_list($list) { $text = ''; foreach ($list as $key => $item) { $text .= "$key:$item "; } return $text; }
$grow = [1]; foreach ($grow as &$item) { if (count($grow) < 5) { $grow[] = $item + 1; } } unset($item); echo implode_list($grow), "\n";
$copy = $grow; foreach ($grow as $key => &$item) { if ($key == 1) { unset($grow[2]); } $item = 0; } unset($item);
echo implode_list($grow), implode_list($copy), "\n";
foreach ([5, 6] as &$item) { $item++; echo $item; } echo "\n"; unset($item);
$rows = [[1, 2], [3, 4]]; foreach ($rows as &$row) { foreach ($row as &$cell) { $cell++; } unset($cell); $row[] = 0; } unset($row);
foreach ($rows as $row) { echo implode_list($row); } echo "\n";
$number = 5; foreach ($number as &$item) { } echo "end\n";
