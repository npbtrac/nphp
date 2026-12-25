<?php
// PHP's functions on numbers called with `...` and by call_user_func_array
// only: no call here names one with its values written out, so a compiled
// program carries those functions for these calls alone.
$number_list = [7, 3, 9, 1];
echo max(...$number_list), ' ', min(...$number_list), "\n";
echo max(...[2, 8]), ' ', min(4, ...[6, 5]), "\n";
echo abs(...[-12]), ' ', intdiv(...[17, 5]), ' ', round(...[2.567, 2]), "\n";
echo mt_rand(...[4, 4]), ' ', rand(...[6, 6]), "\n";
$pair_list = [2, 10];
echo pow(...$pair_list), ' ', fmod(...[7.5, 2]), ' ', sqrt(...[81]), "\n";
echo call_user_func_array('max', [3, 11, 5]), ' ', call_user_func_array('floor', [4.9]), "\n";
echo call_user_func_array('base_convert', ['ff', 16, 2]), ' ', dechex(...[255]), "\n";
function give_largest(...$given_numbers)
{
    return max(...$given_numbers);
}
$largest_total = 0;
for ($turn_index = 1; $turn_index <= 5; $turn_index++) {
    $largest_total += give_largest($turn_index, 2 * $turn_index, 3);
}
echo $largest_total, "\n";
mt_srand(...[42]);
$first_number = mt_rand(...[1, 1000]);
mt_srand(...[42]);
echo $first_number === mt_rand(...[1, 1000]) ? 'same' : 'other', "\n";
echo max(...[]);
