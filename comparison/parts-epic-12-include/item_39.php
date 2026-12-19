<?php
$item_count++;
$number_total = $number_total + $block_number + 39;
$number_check = 39 + $number_check + $block_number;

// Epic 14: a function declared in an included file, called above its
// declaration with a value from rand().
$item_number = rand(0, 1000);
$number_total = $number_total + add_item_39($item_number);
$number_check = $number_check + $item_number + 39;
function add_item_39($item_number) {
    return $item_number + 39;
}

// Epic 15: __FILE__, __DIR__ and __LINE__ in an included file, and the
// file's own return value, which include gives.
if (__FILE__ === __DIR__ . '/item_39.php') {
    $number_total = $number_total + __LINE__;
    $number_check = $number_check + 18;
}

// Epic 16: a variable with no value read with @, and a setting read.
$number_total = $number_total + @$missing_value + (ini_get('display_errors') === '1');
$number_check = $number_check + 1;
return 1;
