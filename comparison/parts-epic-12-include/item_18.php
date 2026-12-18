<?php
$item_count++;
$number_total = $number_total + $block_number + 18;
$number_check = 18 + $number_check + $block_number;

// Epic 14: a function declared in an included file, called above its
// declaration with a value from rand().
$item_number = rand(0, 1000);
$number_total = $number_total + add_item_18($item_number);
$number_check = $number_check + $item_number + 18;
function add_item_18($item_number) {
    return $item_number + 18;
}
