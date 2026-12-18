<p>Item 7 of block <?php echo $block_number ?></p>
<?php $item_count++;

// Epic 14: a function declared in an included file, called above its
// declaration with a value from rand().
$item_number = rand(0, 1000);
$number_total = $number_total + add_item_7($item_number);
$number_check = $number_check + $item_number + 7;
function add_item_7($item_number) {
    return $item_number + 7;
}

// Epic 15: __FILE__, __DIR__ and __LINE__ in an included file, and the
// file's own return value, which include gives.
if (__FILE__ === __DIR__ . '/item_7.php') {
    $number_total = $number_total + __LINE__;
    $number_check = $number_check + 16;
}
return 1;
