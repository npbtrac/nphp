<?php
$item_count++;
$number_total = $number_total + $block_number + 21;
$number_check = 21 + $number_check + $block_number;

// Epic 14: a function declared in an included file, called above its
// declaration with a value from rand().
$item_number = rand(0, 1000);
$number_total = $number_total + add_item_21($item_number);
$number_check = $number_check + $item_number + 21;
function add_item_21($item_number) {
    return $item_number + 21;
}
