<?php
$original_value = 1;
$alias_value = &$original_value;
$alias_value = 2;
var_dump($original_value);
unset($alias_value);
$alias_value = 3;
var_dump($original_value);
$number_items = [1, 2, 3];
$element_alias = &$number_items[1];
$element_alias = 20;
$copied_items = $number_items;
$copied_items[1] = 99;
var_dump($number_items, $copied_items);
$target_array = [];
$target_array['bound'] = &$bound_value;
$bound_value = 'through reference';
var_dump($target_array);
function append_item(&$item_list, $new_item)
{
    $item_list[] = $new_item;
}
$shopping_items = [];
append_item($shopping_items, 'tea');
append_item($shopping_items['nested'], 'deep');
var_dump($shopping_items);
