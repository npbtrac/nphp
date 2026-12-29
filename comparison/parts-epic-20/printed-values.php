<?php
// Part of epic 20 (story 2): print_r and var_export into a string, and
// var_dump, print_r and var_export to the output, of values rand() gives.
$same_total = 0;
$text_total = 0;
$text_check = 0;
for ($turn_index = 0; $turn_index < 500000; $turn_index++) {
    $item_number = rand(100, 999);
    $item_list = ['name' => 'item', 'number' => $item_number, 'open' => true, 'sizes' => [1.5, $item_number]];
    $printed_text = print_r($item_list, true);
    $written_code = var_export($item_list, true);
    if ($printed_text[0] === 'A' && $written_code[0] === 'a') { $same_total++; }
    $text_total += (int) var_export($item_number, true) + (int) print_r($item_number, true);
    $text_check += $item_number * 2;
    if ($turn_index % 16 === 0) {
        var_dump($turn_index, 'text', [1, 2.5]);
        print_r([$turn_index]);
        var_export($turn_index);
    }
}
echo "\n", $same_total, ' ', $turn_index, "\n";
echo $text_total, ' ', $text_check, "\n";
