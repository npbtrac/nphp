<?php
// `many_random_places.php` with seeds: every number is PHP's.
function pick_two($turn_index)
{
    return rand(1, 6) * 100 + rand(10, 1) + $turn_index;
}
$number_check = 0;
for ($seed_number = 0; $seed_number < 4; $seed_number++) {
    mt_srand($seed_number * 7919);
    for ($turn_index = 0; $turn_index < 300; $turn_index++) {
        $first_number = rand(0, 3);
        $second_number = rand(9, 0);
        $third_number = rand(-5, 5);
        $fourth_number = rand(7, 7);
        $fifth_number = rand(0, 4294967295);
        $sixth_number = rand(0, 4294967296);
        $seventh_number = rand(PHP_INT_MIN, PHP_INT_MAX);
        $eighth_number = rand(PHP_INT_MAX - 1, PHP_INT_MAX);
        $ninth_number = rand(-9000000000000000000, 9000000000000000000);
        $tenth_number = rand(1, 100) + pick_two($turn_index);
        if ($turn_index % 50 === 0) {
            echo $first_number, ' ', $second_number, ' ', $third_number, ' ', $fourth_number, ' ',
                $fifth_number, ' ', $sixth_number, ' ', $seventh_number, ' ', $eighth_number, ' ',
                $ninth_number, ' ', $tenth_number, "\n";
        }
        $number_mix = $first_number ^ $second_number ^ $third_number ^ $fourth_number
            ^ $fifth_number ^ $sixth_number ^ $seventh_number ^ $eighth_number
            ^ $ninth_number ^ $tenth_number;
        $number_check = (($number_check & 0xFFFFFFFF) * 31) ^ $number_mix;
    }
    echo $number_check, "\n";
}
