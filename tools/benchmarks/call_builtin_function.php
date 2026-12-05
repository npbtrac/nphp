<?php
// 2 million calls of built-in functions.
$total_length = 0;
$sample_text = "hello";
for ($round_index = 0; $round_index < 2000000; $round_index++) {
    $total_length += strlen($sample_text) + count([$round_index]);
}
echo $total_length, "\n";
