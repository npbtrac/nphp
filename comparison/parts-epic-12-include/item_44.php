<?php
$item_count++;
for ($item_index = 0; $item_index < 3; $item_index++) {
    echo $item_index + $block_number;
    ?> <i>row</i>
<?php
    $number_total = $number_total + $item_index;
    $number_check = $item_index + $number_check;
}
