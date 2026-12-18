<?php
$item_count++;
for ($item_index = 0; $item_index < 3; $item_index++) {
    echo $item_index + $block_number;
    ?> <i>row</i>
<?php
    $number_total = $number_total + $item_index;
    $number_check = $item_index + $number_check;
}

// Epic 14: a function declared in an included file, called above its
// declaration with a value from rand().
$item_number = rand(0, 1000);
$number_total = $number_total + add_item_14($item_number);
$number_check = $number_check + $item_number + 14;
function add_item_14($item_number) {
    return $item_number + 14;
}
