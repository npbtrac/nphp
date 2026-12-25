<?php
// The numbers after a seed, for ranges written in the script (epic 20,
// story 6): of one number, of a power of two, so wide that words are
// often picked again, wider than 32 bits; past the 624 numbers the
// generator makes at once, and in the old variant.
mt_srand(20);
$range_total = 0;
for ($turn_index = 0; $turn_index < 700; $turn_index++) {
    $range_total = (($range_total * 31) ^ mt_rand(0, 0)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(5, 5)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(0, 1)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(1, 6)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(1, 1000)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(0, 255)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(-128, 127)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(-50, -3)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(0, 2147483647)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(0, 2147483646)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(1, 2147483647)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(0, 4294967294)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(0, 4294967295)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(0, 4294967296)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(-3000000000, 1000000000)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(0, 3221225471)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(0, 2863311531)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(9223372036854775000, 9223372036854775807)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(0, 9223372036854775807)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(-9223372036854775807, 9223372036854775807)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(300, 1299)) % 1000000007;
    if ($turn_index % 100 == 0) {
        echo $range_total, ' ';
    }
}
echo $range_total, "\n";
srand(-5);
$range_total = 0;
for ($turn_index = 0; $turn_index < 650; $turn_index++) {
    $range_total = (($range_total * 31) ^ rand(0, 0)) % 1000000007;
    $range_total = (($range_total * 31) ^ rand(5, 5)) % 1000000007;
    $range_total = (($range_total * 31) ^ rand(0, 1)) % 1000000007;
    $range_total = (($range_total * 31) ^ rand(1, 6)) % 1000000007;
    $range_total = (($range_total * 31) ^ rand(1, 1000)) % 1000000007;
    $range_total = (($range_total * 31) ^ rand(0, 255)) % 1000000007;
    $range_total = (($range_total * 31) ^ rand(-128, 127)) % 1000000007;
    $range_total = (($range_total * 31) ^ rand(-50, -3)) % 1000000007;
    $range_total = (($range_total * 31) ^ rand(0, 2147483647)) % 1000000007;
    $range_total = (($range_total * 31) ^ rand(0, 2147483646)) % 1000000007;
    $range_total = (($range_total * 31) ^ rand(1, 2147483647)) % 1000000007;
    $range_total = (($range_total * 31) ^ rand(0, 4294967294)) % 1000000007;
    $range_total = (($range_total * 31) ^ rand(0, 4294967295)) % 1000000007;
    $range_total = (($range_total * 31) ^ rand(0, 4294967296)) % 1000000007;
    $range_total = (($range_total * 31) ^ rand(-3000000000, 1000000000)) % 1000000007;
    $range_total = (($range_total * 31) ^ rand(0, 3221225471)) % 1000000007;
    $range_total = (($range_total * 31) ^ rand(0, 2863311531)) % 1000000007;
    $range_total = (($range_total * 31) ^ rand(9223372036854775000, 9223372036854775807)) % 1000000007;
    $range_total = (($range_total * 31) ^ rand(0, 9223372036854775807)) % 1000000007;
    $range_total = (($range_total * 31) ^ rand(-9223372036854775807, 9223372036854775807)) % 1000000007;
    $range_total = (($range_total * 31) ^ rand(300, 1299)) % 1000000007;
    if ($turn_index % 100 == 0) {
        echo $range_total, ' ';
    }
}
echo $range_total, "\n";
echo mt_rand(), ' ', rand(), ' ', mt_rand(1, 10), ' ', rand(10, 1), "\n";
mt_srand(7, 1);
$range_total = 0;
for ($turn_index = 0; $turn_index < 100; $turn_index++) {
    $range_total = (($range_total * 31) ^ mt_rand(0, 0)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(5, 5)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(0, 1)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(1, 6)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(1, 1000)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(0, 255)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(-128, 127)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(-50, -3)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(0, 2147483647)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(0, 2147483646)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(1, 2147483647)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(0, 4294967294)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(0, 4294967295)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(0, 4294967296)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(-3000000000, 1000000000)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(0, 3221225471)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(0, 2863311531)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(9223372036854775000, 9223372036854775807)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(0, 9223372036854775807)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(-9223372036854775807, 9223372036854775807)) % 1000000007;
    $range_total = (($range_total * 31) ^ mt_rand(300, 1299)) % 1000000007;
    if ($turn_index % 100 == 0) {
        echo $range_total, ' ';
    }
}
echo $range_total, "\n";
mt_srand(1);
echo mt_rand(1, 100), ' ', mt_rand(1, 100), ' ', rand(6, 1), "\n";
