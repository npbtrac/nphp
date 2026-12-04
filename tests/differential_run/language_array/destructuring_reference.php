<?php
// Destructuring by reference: `[$a, &$b] = $source` and
// `foreach ($items as [$a, &$b])` bind each `&` item to its element.
$source_items = [1, [2, 3], 'k' => 4];
[$first_value, [&$inner_value, $other_value]] = $source_items;
$inner_value = 20;
var_dump($source_items, $first_value, $other_value);
['k' => &$keyed_value, 'new' => &$created_value] = $source_items;
$keyed_value = 40; $created_value = 'made';
var_dump($source_items);
$pair_items = [[1, [5]], [2, [6]]];
foreach ($pair_items as $pair_key => [$plain_value, &$list_items]) {
    $list_items[] = $plain_value * 10;
}
var_dump($pair_items);
foreach ($pair_items as list(, list(&$nested_value))) { $nested_value++; }
var_dump($pair_items);
function &get_store_items() { static $store_items = [[0]]; return $store_items; }
[[&$static_value]] = get_store_items();
$static_value = 'via call';
var_dump(get_store_items());
$object_value = new stdClass; $object_value->list_items = [1, 2];
[, &$second_value] = $object_value->list_items;
$second_value = 'b';
var_dump($object_value);
$result_value = ([&$x_value] = $source_items);
var_dump($result_value[0], $x_value);
$null_value = null;
[&$from_null] = $null_value;
var_dump($null_value);
$string_value = 'abc';
try { [&$char_value] = $string_value; } catch (Error $thrown_error) { echo get_class($thrown_error), ": ", $thrown_error->getMessage(), "\n"; }
var_dump(get_defined_vars() === array_filter(get_defined_vars(), fn ($k) => $k[0] !== "\0", ARRAY_FILTER_USE_KEY));
