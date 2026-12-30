<?php
// Part of epic 20 (story 3): the functions that cut a string. Each turn
// cuts a path made of numbers rand() gives; the totals are counted in two
// ways and must agree.
$number_total = 0;
$number_check = 0;
$same_total = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $first_number = rand(100, 999);
    $second_number = rand(10, 99);
    $path_text = "/users/$first_number/orders/$second_number.html";
    // Parts by their places.
    $number_total += (int) substr($path_text, 7, 3) + (int) substr($path_text, -7, -5);
    $number_check += $first_number + $second_number;
    if (substr($path_text, 11, 6) === 'orders') { $same_total++; }
    // From what is found on, and before it.
    if (strstr($path_text, '.') === '.html') { $same_total++; }
    $number_total += (int) substr(strrchr($path_text, '/'), 1);
    $number_check += $second_number;
    if (stristr($path_text, '/ORDERS', true) === "/users/$first_number") { $same_total++; }
    // A part replaced.
    if (substr_replace($path_text, 'items', 11, 6) === "/users/$first_number/items/$second_number.html") { $same_total++; }
}
echo $number_total, ' ', $number_check, "\n";
echo $same_total, ' ', $turn_index * 4, "\n";
