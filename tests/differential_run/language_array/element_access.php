<?php
$data_map = ['name' => 'Ann', 'tag_items' => ['x', 'y'], 7 => 'seven'];
var_dump($data_map['name'], $data_map['tag_items'][1], $data_map['7'], $data_map[7.0]);
echo $data_map['missing'];
echo $data_map['tag_items'][5];
$null_value = null;
echo $null_value['key'];
$int_value = 5;
echo $int_value[0];
$text_value = "abcdef";
var_dump($text_value[0], $text_value[-1], $text_value["2"], $text_value[1.9], $text_value["1x"]);
echo $text_value[10];
var_dump(isset($data_map['name']), isset($data_map['nope']), isset($data_map['tag_items'][0]), isset($text_value[3]), isset($text_value[30]));
var_dump(empty($data_map['name']), empty($data_map['nope']), $data_map['nope'] ?? 'default', $undefined_array['a']['b'] ?? 'deep default');
