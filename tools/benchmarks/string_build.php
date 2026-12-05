<?php
// 1 million strings built by interpolation and concatenation.
$total_length = 0;
for ($round_index = 0; $round_index < 1000000; $round_index++) {
    $item_text = "item $round_index: " . ($round_index * 2) . '<br>';
    $total_length += strlen($item_text);
}
echo $total_length, "\n";
