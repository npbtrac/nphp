<?php
// Part of epic 20 (story 3): the functions that compare and measure
// strings. Each turn compares names made of numbers rand() gives; the
// totals are counted in two ways and must agree.
$order_total = 0;
$order_check = 0;
$length_total = 0;
$length_check = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $first_number = rand(100, 999);
    $second_number = rand(100, 999);
    $first_name = 'file' . $first_number;
    $second_name = 'file' . $second_number;
    $number_order = $first_number <=> $second_number;
    // By their bytes, in any case, and by the numbers in them.
    $order_total += strcmp($first_name, $second_name) <=> 0;
    $order_total += strcasecmp($first_name, 'FILE' . $second_number) <=> 0;
    $order_total += strnatcmp($first_name, $second_name);
    $order_check += 3 * $number_order;
    // Only their starts.
    $order_total += strncmp($first_name, $second_name, 4) + strncasecmp($first_name, 'FILM', 3);
    $order_total += substr_compare($first_name, "$first_number", 4);
    // Their lengths, and the bytes of a start.
    $length_total += strlen($first_name) + strlen($second_name) * 2;
    $length_check += 21;
    $length_total += strspn($first_name, 'efil') + strcspn($second_name, '0123456789');
    $length_check += 8;
}
echo $order_total, ' ', $order_check, "\n";
echo $length_total, ' ', $length_check, "\n";
