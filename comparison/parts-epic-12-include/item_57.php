<?php
$item_count++;
$number_total = $number_total + $block_number + 57;
$number_check = 57 + $number_check + $block_number;

// Epic 14: a function declared in an included file, called above its
// declaration with a value from rand().
$item_number = rand(0, 1000);
$number_total = $number_total + add_item_57($item_number);
$number_check = $number_check + $item_number + 57;
function add_item_57($item_number) {
    return $item_number + 57;
}
