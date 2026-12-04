<?php
// array_walk() walks the array itself, as php-src's php_array_walk() does:
// elements the callback adds are visited, removed ones skipped, and an
// array the callback replaces is walked from its start.
class Holder { public array $item_list = ['a'];
  function walk_items(): void { array_walk($this->item_list, function ($item_value, $item_key) { echo "visit $item_key=$item_value\n"; if (count($this->item_list) < 4) { $this->item_list[] = $item_value . 'x'; } }); } }
(new Holder)->walk_items();
$plain_list = [1, 2, 3];
array_walk($plain_list, function (&$item_value, $item_key) use (&$plain_list) { echo "plain $item_key\n"; if ($item_key === 0) { unset($plain_list[1]); $plain_list[] = 9; } $item_value *= 10; });
var_dump($plain_list);
$nested_list = ['k' => ['x' => 1]];
array_walk_recursive($nested_list, function (&$leaf_value) { $leaf_value++; });
var_dump($nested_list);
$kept_list = ['a' => 1, 'b' => 2];
$saved_reference = null;
array_walk($kept_list, function (&$item_value, $item_key, $prefix_text) use (&$saved_reference) { if ($item_key === 'a') { $saved_reference = &$item_value; } $item_value = $prefix_text . $item_value; }, 'p-');
$saved_reference = 'changed through reference';
$copy_list = $kept_list; $copy_list['b'] = 'copy only';
var_dump($kept_list, $copy_list);
$throw_list = [1, 2, 3];
try { array_walk($throw_list, function (&$item_value) { $item_value++; if ($item_value === 3) { throw new RuntimeException('stop'); } }); } catch (RuntimeException $e) { echo "caught ", $e->getMessage(), "\n"; }
$throw_copy = $throw_list; $throw_copy[0] = 'x';
var_dump($throw_list);
$object_value = new stdClass; $object_value->first_value = 1; $object_value->second_value = 2;
array_walk($object_value, function (&$item_value, $item_key) { echo "object $item_key\n"; $item_value = 0; });
var_dump($object_value);
$replace_list = [1, 2, 3];
array_walk($replace_list, function ($item_value, $item_key) use (&$replace_list) { echo "replace $item_key\n"; if ($item_key === 0) { $replace_list = ['x' => 'new']; } });
var_dump($replace_list);
