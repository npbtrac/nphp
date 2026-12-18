<p>Item 40 of block <?php echo $block_number ?></p>
<?php $item_count++;

// Epic 14: a function declared in an included file, called above its
// declaration with a value from rand().
$item_number = rand(0, 1000);
$number_total = $number_total + add_item_40($item_number);
$number_check = $number_check + $item_number + 40;
function add_item_40($item_number) {
    return $item_number + 40;
}
