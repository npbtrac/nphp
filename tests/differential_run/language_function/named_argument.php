<?php
function describe_item($item_name, $item_count = 1, $item_unit = "piece")
{
    return $item_count . " " . $item_unit . " of " . $item_name . "\n";
}
echo describe_item("tea", item_unit: "cup");
echo describe_item(item_unit: "kg", item_name: "rice", item_count: 2);
function collect_rest($first_value, ...$rest_items)
{
    var_dump($first_value, $rest_items);
}
collect_rest(1, 2, 3);
collect_rest(1, 2, extra_key: 4);
collect_rest(...collect_spread());
function collect_spread()
{
    return null;
}
