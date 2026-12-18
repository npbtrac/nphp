<?php
// Every comparison on whole numbers, floats (with INF, NAN, -0.0 and
// numbers past 2^53), true, false, null and strings, in variables: in
// jumps, into variables and two at once; then ! and + on them.
$infinity = 1e308 * 10;
$value_0 = 0;
$value_1 = 1;
$value_2 = -1;
$value_3 = 9007199254740993;
$value_4 = 9223372036854775807;
$value_5 = -9223372036854775807 - 1;
$value_6 = 0.0;
$value_7 = -0.0;
$value_8 = 0.5;
$value_9 = 1.0;
$value_10 = 9007199254740992.0;
$value_11 = 9.2233720368547758E18;
$value_12 = $infinity;
$value_13 = -$infinity;
$value_14 = $infinity - $infinity;
$value_15 = true;
$value_16 = false;
$value_17 = null;
$value_18 = "1";
$value_19 = "1.0";
$value_20 = " 1";
$value_21 = "abc";
$value_22 = "";
echo '0 0 ', ($value_0 == $value_0 ? '1' : '0') . ($value_0 != $value_0 ? '1' : '0') . ($value_0 === $value_0 ? '1' : '0') . ($value_0 !== $value_0 ? '1' : '0') . ($value_0 < $value_0 ? '1' : '0') . ($value_0 <= $value_0 ? '1' : '0') . ($value_0 > $value_0 ? '1' : '0') . ($value_0 >= $value_0 ? '1' : '0'), ' ';
if ($value_0 < $value_0 || $value_0 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_0 && $value_0 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_0; $other_value = !($value_0 === $value_0); echo $compared_value + $other_value, "\n";
echo '0 1 ', ($value_0 == $value_1 ? '1' : '0') . ($value_0 != $value_1 ? '1' : '0') . ($value_0 === $value_1 ? '1' : '0') . ($value_0 !== $value_1 ? '1' : '0') . ($value_0 < $value_1 ? '1' : '0') . ($value_0 <= $value_1 ? '1' : '0') . ($value_0 > $value_1 ? '1' : '0') . ($value_0 >= $value_1 ? '1' : '0'), ' ';
if ($value_0 < $value_1 || $value_0 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_1 && $value_0 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_1; $other_value = !($value_0 === $value_1); echo $compared_value + $other_value, "\n";
echo '0 2 ', ($value_0 == $value_2 ? '1' : '0') . ($value_0 != $value_2 ? '1' : '0') . ($value_0 === $value_2 ? '1' : '0') . ($value_0 !== $value_2 ? '1' : '0') . ($value_0 < $value_2 ? '1' : '0') . ($value_0 <= $value_2 ? '1' : '0') . ($value_0 > $value_2 ? '1' : '0') . ($value_0 >= $value_2 ? '1' : '0'), ' ';
if ($value_0 < $value_2 || $value_0 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_2 && $value_0 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_2; $other_value = !($value_0 === $value_2); echo $compared_value + $other_value, "\n";
echo '0 3 ', ($value_0 == $value_3 ? '1' : '0') . ($value_0 != $value_3 ? '1' : '0') . ($value_0 === $value_3 ? '1' : '0') . ($value_0 !== $value_3 ? '1' : '0') . ($value_0 < $value_3 ? '1' : '0') . ($value_0 <= $value_3 ? '1' : '0') . ($value_0 > $value_3 ? '1' : '0') . ($value_0 >= $value_3 ? '1' : '0'), ' ';
if ($value_0 < $value_3 || $value_0 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_3 && $value_0 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_3; $other_value = !($value_0 === $value_3); echo $compared_value + $other_value, "\n";
echo '0 4 ', ($value_0 == $value_4 ? '1' : '0') . ($value_0 != $value_4 ? '1' : '0') . ($value_0 === $value_4 ? '1' : '0') . ($value_0 !== $value_4 ? '1' : '0') . ($value_0 < $value_4 ? '1' : '0') . ($value_0 <= $value_4 ? '1' : '0') . ($value_0 > $value_4 ? '1' : '0') . ($value_0 >= $value_4 ? '1' : '0'), ' ';
if ($value_0 < $value_4 || $value_0 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_4 && $value_0 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_4; $other_value = !($value_0 === $value_4); echo $compared_value + $other_value, "\n";
echo '0 5 ', ($value_0 == $value_5 ? '1' : '0') . ($value_0 != $value_5 ? '1' : '0') . ($value_0 === $value_5 ? '1' : '0') . ($value_0 !== $value_5 ? '1' : '0') . ($value_0 < $value_5 ? '1' : '0') . ($value_0 <= $value_5 ? '1' : '0') . ($value_0 > $value_5 ? '1' : '0') . ($value_0 >= $value_5 ? '1' : '0'), ' ';
if ($value_0 < $value_5 || $value_0 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_5 && $value_0 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_5; $other_value = !($value_0 === $value_5); echo $compared_value + $other_value, "\n";
echo '0 6 ', ($value_0 == $value_6 ? '1' : '0') . ($value_0 != $value_6 ? '1' : '0') . ($value_0 === $value_6 ? '1' : '0') . ($value_0 !== $value_6 ? '1' : '0') . ($value_0 < $value_6 ? '1' : '0') . ($value_0 <= $value_6 ? '1' : '0') . ($value_0 > $value_6 ? '1' : '0') . ($value_0 >= $value_6 ? '1' : '0'), ' ';
if ($value_0 < $value_6 || $value_0 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_6 && $value_0 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_6; $other_value = !($value_0 === $value_6); echo $compared_value + $other_value, "\n";
echo '0 7 ', ($value_0 == $value_7 ? '1' : '0') . ($value_0 != $value_7 ? '1' : '0') . ($value_0 === $value_7 ? '1' : '0') . ($value_0 !== $value_7 ? '1' : '0') . ($value_0 < $value_7 ? '1' : '0') . ($value_0 <= $value_7 ? '1' : '0') . ($value_0 > $value_7 ? '1' : '0') . ($value_0 >= $value_7 ? '1' : '0'), ' ';
if ($value_0 < $value_7 || $value_0 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_7 && $value_0 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_7; $other_value = !($value_0 === $value_7); echo $compared_value + $other_value, "\n";
echo '0 8 ', ($value_0 == $value_8 ? '1' : '0') . ($value_0 != $value_8 ? '1' : '0') . ($value_0 === $value_8 ? '1' : '0') . ($value_0 !== $value_8 ? '1' : '0') . ($value_0 < $value_8 ? '1' : '0') . ($value_0 <= $value_8 ? '1' : '0') . ($value_0 > $value_8 ? '1' : '0') . ($value_0 >= $value_8 ? '1' : '0'), ' ';
if ($value_0 < $value_8 || $value_0 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_8 && $value_0 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_8; $other_value = !($value_0 === $value_8); echo $compared_value + $other_value, "\n";
echo '0 9 ', ($value_0 == $value_9 ? '1' : '0') . ($value_0 != $value_9 ? '1' : '0') . ($value_0 === $value_9 ? '1' : '0') . ($value_0 !== $value_9 ? '1' : '0') . ($value_0 < $value_9 ? '1' : '0') . ($value_0 <= $value_9 ? '1' : '0') . ($value_0 > $value_9 ? '1' : '0') . ($value_0 >= $value_9 ? '1' : '0'), ' ';
if ($value_0 < $value_9 || $value_0 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_9 && $value_0 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_9; $other_value = !($value_0 === $value_9); echo $compared_value + $other_value, "\n";
echo '0 10 ', ($value_0 == $value_10 ? '1' : '0') . ($value_0 != $value_10 ? '1' : '0') . ($value_0 === $value_10 ? '1' : '0') . ($value_0 !== $value_10 ? '1' : '0') . ($value_0 < $value_10 ? '1' : '0') . ($value_0 <= $value_10 ? '1' : '0') . ($value_0 > $value_10 ? '1' : '0') . ($value_0 >= $value_10 ? '1' : '0'), ' ';
if ($value_0 < $value_10 || $value_0 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_10 && $value_0 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_10; $other_value = !($value_0 === $value_10); echo $compared_value + $other_value, "\n";
echo '0 11 ', ($value_0 == $value_11 ? '1' : '0') . ($value_0 != $value_11 ? '1' : '0') . ($value_0 === $value_11 ? '1' : '0') . ($value_0 !== $value_11 ? '1' : '0') . ($value_0 < $value_11 ? '1' : '0') . ($value_0 <= $value_11 ? '1' : '0') . ($value_0 > $value_11 ? '1' : '0') . ($value_0 >= $value_11 ? '1' : '0'), ' ';
if ($value_0 < $value_11 || $value_0 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_11 && $value_0 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_11; $other_value = !($value_0 === $value_11); echo $compared_value + $other_value, "\n";
echo '0 12 ', ($value_0 == $value_12 ? '1' : '0') . ($value_0 != $value_12 ? '1' : '0') . ($value_0 === $value_12 ? '1' : '0') . ($value_0 !== $value_12 ? '1' : '0') . ($value_0 < $value_12 ? '1' : '0') . ($value_0 <= $value_12 ? '1' : '0') . ($value_0 > $value_12 ? '1' : '0') . ($value_0 >= $value_12 ? '1' : '0'), ' ';
if ($value_0 < $value_12 || $value_0 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_12 && $value_0 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_12; $other_value = !($value_0 === $value_12); echo $compared_value + $other_value, "\n";
echo '0 13 ', ($value_0 == $value_13 ? '1' : '0') . ($value_0 != $value_13 ? '1' : '0') . ($value_0 === $value_13 ? '1' : '0') . ($value_0 !== $value_13 ? '1' : '0') . ($value_0 < $value_13 ? '1' : '0') . ($value_0 <= $value_13 ? '1' : '0') . ($value_0 > $value_13 ? '1' : '0') . ($value_0 >= $value_13 ? '1' : '0'), ' ';
if ($value_0 < $value_13 || $value_0 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_13 && $value_0 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_13; $other_value = !($value_0 === $value_13); echo $compared_value + $other_value, "\n";
echo '0 14 ', ($value_0 == $value_14 ? '1' : '0') . ($value_0 != $value_14 ? '1' : '0') . ($value_0 === $value_14 ? '1' : '0') . ($value_0 !== $value_14 ? '1' : '0') . ($value_0 < $value_14 ? '1' : '0') . ($value_0 <= $value_14 ? '1' : '0') . ($value_0 > $value_14 ? '1' : '0') . ($value_0 >= $value_14 ? '1' : '0'), ' ';
if ($value_0 < $value_14 || $value_0 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_14 && $value_0 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_14; $other_value = !($value_0 === $value_14); echo $compared_value + $other_value, "\n";
echo '0 15 ', ($value_0 == $value_15 ? '1' : '0') . ($value_0 != $value_15 ? '1' : '0') . ($value_0 === $value_15 ? '1' : '0') . ($value_0 !== $value_15 ? '1' : '0') . ($value_0 < $value_15 ? '1' : '0') . ($value_0 <= $value_15 ? '1' : '0') . ($value_0 > $value_15 ? '1' : '0') . ($value_0 >= $value_15 ? '1' : '0'), ' ';
if ($value_0 < $value_15 || $value_0 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_15 && $value_0 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_15; $other_value = !($value_0 === $value_15); echo $compared_value + $other_value, "\n";
echo '0 16 ', ($value_0 == $value_16 ? '1' : '0') . ($value_0 != $value_16 ? '1' : '0') . ($value_0 === $value_16 ? '1' : '0') . ($value_0 !== $value_16 ? '1' : '0') . ($value_0 < $value_16 ? '1' : '0') . ($value_0 <= $value_16 ? '1' : '0') . ($value_0 > $value_16 ? '1' : '0') . ($value_0 >= $value_16 ? '1' : '0'), ' ';
if ($value_0 < $value_16 || $value_0 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_16 && $value_0 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_16; $other_value = !($value_0 === $value_16); echo $compared_value + $other_value, "\n";
echo '0 17 ', ($value_0 == $value_17 ? '1' : '0') . ($value_0 != $value_17 ? '1' : '0') . ($value_0 === $value_17 ? '1' : '0') . ($value_0 !== $value_17 ? '1' : '0') . ($value_0 < $value_17 ? '1' : '0') . ($value_0 <= $value_17 ? '1' : '0') . ($value_0 > $value_17 ? '1' : '0') . ($value_0 >= $value_17 ? '1' : '0'), ' ';
if ($value_0 < $value_17 || $value_0 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_17 && $value_0 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_17; $other_value = !($value_0 === $value_17); echo $compared_value + $other_value, "\n";
echo '0 18 ', ($value_0 == $value_18 ? '1' : '0') . ($value_0 != $value_18 ? '1' : '0') . ($value_0 === $value_18 ? '1' : '0') . ($value_0 !== $value_18 ? '1' : '0') . ($value_0 < $value_18 ? '1' : '0') . ($value_0 <= $value_18 ? '1' : '0') . ($value_0 > $value_18 ? '1' : '0') . ($value_0 >= $value_18 ? '1' : '0'), ' ';
if ($value_0 < $value_18 || $value_0 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_18 && $value_0 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_18; $other_value = !($value_0 === $value_18); echo $compared_value + $other_value, "\n";
echo '0 19 ', ($value_0 == $value_19 ? '1' : '0') . ($value_0 != $value_19 ? '1' : '0') . ($value_0 === $value_19 ? '1' : '0') . ($value_0 !== $value_19 ? '1' : '0') . ($value_0 < $value_19 ? '1' : '0') . ($value_0 <= $value_19 ? '1' : '0') . ($value_0 > $value_19 ? '1' : '0') . ($value_0 >= $value_19 ? '1' : '0'), ' ';
if ($value_0 < $value_19 || $value_0 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_19 && $value_0 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_19; $other_value = !($value_0 === $value_19); echo $compared_value + $other_value, "\n";
echo '0 20 ', ($value_0 == $value_20 ? '1' : '0') . ($value_0 != $value_20 ? '1' : '0') . ($value_0 === $value_20 ? '1' : '0') . ($value_0 !== $value_20 ? '1' : '0') . ($value_0 < $value_20 ? '1' : '0') . ($value_0 <= $value_20 ? '1' : '0') . ($value_0 > $value_20 ? '1' : '0') . ($value_0 >= $value_20 ? '1' : '0'), ' ';
if ($value_0 < $value_20 || $value_0 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_20 && $value_0 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_20; $other_value = !($value_0 === $value_20); echo $compared_value + $other_value, "\n";
echo '0 21 ', ($value_0 == $value_21 ? '1' : '0') . ($value_0 != $value_21 ? '1' : '0') . ($value_0 === $value_21 ? '1' : '0') . ($value_0 !== $value_21 ? '1' : '0') . ($value_0 < $value_21 ? '1' : '0') . ($value_0 <= $value_21 ? '1' : '0') . ($value_0 > $value_21 ? '1' : '0') . ($value_0 >= $value_21 ? '1' : '0'), ' ';
if ($value_0 < $value_21 || $value_0 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_21 && $value_0 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_21; $other_value = !($value_0 === $value_21); echo $compared_value + $other_value, "\n";
echo '0 22 ', ($value_0 == $value_22 ? '1' : '0') . ($value_0 != $value_22 ? '1' : '0') . ($value_0 === $value_22 ? '1' : '0') . ($value_0 !== $value_22 ? '1' : '0') . ($value_0 < $value_22 ? '1' : '0') . ($value_0 <= $value_22 ? '1' : '0') . ($value_0 > $value_22 ? '1' : '0') . ($value_0 >= $value_22 ? '1' : '0'), ' ';
if ($value_0 < $value_22 || $value_0 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_0 >= $value_22 && $value_0 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_0 <= $value_22; $other_value = !($value_0 === $value_22); echo $compared_value + $other_value, "\n";
echo '1 0 ', ($value_1 == $value_0 ? '1' : '0') . ($value_1 != $value_0 ? '1' : '0') . ($value_1 === $value_0 ? '1' : '0') . ($value_1 !== $value_0 ? '1' : '0') . ($value_1 < $value_0 ? '1' : '0') . ($value_1 <= $value_0 ? '1' : '0') . ($value_1 > $value_0 ? '1' : '0') . ($value_1 >= $value_0 ? '1' : '0'), ' ';
if ($value_1 < $value_0 || $value_1 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_0 && $value_1 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_0; $other_value = !($value_1 === $value_0); echo $compared_value + $other_value, "\n";
echo '1 1 ', ($value_1 == $value_1 ? '1' : '0') . ($value_1 != $value_1 ? '1' : '0') . ($value_1 === $value_1 ? '1' : '0') . ($value_1 !== $value_1 ? '1' : '0') . ($value_1 < $value_1 ? '1' : '0') . ($value_1 <= $value_1 ? '1' : '0') . ($value_1 > $value_1 ? '1' : '0') . ($value_1 >= $value_1 ? '1' : '0'), ' ';
if ($value_1 < $value_1 || $value_1 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_1 && $value_1 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_1; $other_value = !($value_1 === $value_1); echo $compared_value + $other_value, "\n";
echo '1 2 ', ($value_1 == $value_2 ? '1' : '0') . ($value_1 != $value_2 ? '1' : '0') . ($value_1 === $value_2 ? '1' : '0') . ($value_1 !== $value_2 ? '1' : '0') . ($value_1 < $value_2 ? '1' : '0') . ($value_1 <= $value_2 ? '1' : '0') . ($value_1 > $value_2 ? '1' : '0') . ($value_1 >= $value_2 ? '1' : '0'), ' ';
if ($value_1 < $value_2 || $value_1 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_2 && $value_1 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_2; $other_value = !($value_1 === $value_2); echo $compared_value + $other_value, "\n";
echo '1 3 ', ($value_1 == $value_3 ? '1' : '0') . ($value_1 != $value_3 ? '1' : '0') . ($value_1 === $value_3 ? '1' : '0') . ($value_1 !== $value_3 ? '1' : '0') . ($value_1 < $value_3 ? '1' : '0') . ($value_1 <= $value_3 ? '1' : '0') . ($value_1 > $value_3 ? '1' : '0') . ($value_1 >= $value_3 ? '1' : '0'), ' ';
if ($value_1 < $value_3 || $value_1 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_3 && $value_1 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_3; $other_value = !($value_1 === $value_3); echo $compared_value + $other_value, "\n";
echo '1 4 ', ($value_1 == $value_4 ? '1' : '0') . ($value_1 != $value_4 ? '1' : '0') . ($value_1 === $value_4 ? '1' : '0') . ($value_1 !== $value_4 ? '1' : '0') . ($value_1 < $value_4 ? '1' : '0') . ($value_1 <= $value_4 ? '1' : '0') . ($value_1 > $value_4 ? '1' : '0') . ($value_1 >= $value_4 ? '1' : '0'), ' ';
if ($value_1 < $value_4 || $value_1 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_4 && $value_1 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_4; $other_value = !($value_1 === $value_4); echo $compared_value + $other_value, "\n";
echo '1 5 ', ($value_1 == $value_5 ? '1' : '0') . ($value_1 != $value_5 ? '1' : '0') . ($value_1 === $value_5 ? '1' : '0') . ($value_1 !== $value_5 ? '1' : '0') . ($value_1 < $value_5 ? '1' : '0') . ($value_1 <= $value_5 ? '1' : '0') . ($value_1 > $value_5 ? '1' : '0') . ($value_1 >= $value_5 ? '1' : '0'), ' ';
if ($value_1 < $value_5 || $value_1 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_5 && $value_1 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_5; $other_value = !($value_1 === $value_5); echo $compared_value + $other_value, "\n";
echo '1 6 ', ($value_1 == $value_6 ? '1' : '0') . ($value_1 != $value_6 ? '1' : '0') . ($value_1 === $value_6 ? '1' : '0') . ($value_1 !== $value_6 ? '1' : '0') . ($value_1 < $value_6 ? '1' : '0') . ($value_1 <= $value_6 ? '1' : '0') . ($value_1 > $value_6 ? '1' : '0') . ($value_1 >= $value_6 ? '1' : '0'), ' ';
if ($value_1 < $value_6 || $value_1 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_6 && $value_1 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_6; $other_value = !($value_1 === $value_6); echo $compared_value + $other_value, "\n";
echo '1 7 ', ($value_1 == $value_7 ? '1' : '0') . ($value_1 != $value_7 ? '1' : '0') . ($value_1 === $value_7 ? '1' : '0') . ($value_1 !== $value_7 ? '1' : '0') . ($value_1 < $value_7 ? '1' : '0') . ($value_1 <= $value_7 ? '1' : '0') . ($value_1 > $value_7 ? '1' : '0') . ($value_1 >= $value_7 ? '1' : '0'), ' ';
if ($value_1 < $value_7 || $value_1 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_7 && $value_1 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_7; $other_value = !($value_1 === $value_7); echo $compared_value + $other_value, "\n";
echo '1 8 ', ($value_1 == $value_8 ? '1' : '0') . ($value_1 != $value_8 ? '1' : '0') . ($value_1 === $value_8 ? '1' : '0') . ($value_1 !== $value_8 ? '1' : '0') . ($value_1 < $value_8 ? '1' : '0') . ($value_1 <= $value_8 ? '1' : '0') . ($value_1 > $value_8 ? '1' : '0') . ($value_1 >= $value_8 ? '1' : '0'), ' ';
if ($value_1 < $value_8 || $value_1 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_8 && $value_1 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_8; $other_value = !($value_1 === $value_8); echo $compared_value + $other_value, "\n";
echo '1 9 ', ($value_1 == $value_9 ? '1' : '0') . ($value_1 != $value_9 ? '1' : '0') . ($value_1 === $value_9 ? '1' : '0') . ($value_1 !== $value_9 ? '1' : '0') . ($value_1 < $value_9 ? '1' : '0') . ($value_1 <= $value_9 ? '1' : '0') . ($value_1 > $value_9 ? '1' : '0') . ($value_1 >= $value_9 ? '1' : '0'), ' ';
if ($value_1 < $value_9 || $value_1 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_9 && $value_1 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_9; $other_value = !($value_1 === $value_9); echo $compared_value + $other_value, "\n";
echo '1 10 ', ($value_1 == $value_10 ? '1' : '0') . ($value_1 != $value_10 ? '1' : '0') . ($value_1 === $value_10 ? '1' : '0') . ($value_1 !== $value_10 ? '1' : '0') . ($value_1 < $value_10 ? '1' : '0') . ($value_1 <= $value_10 ? '1' : '0') . ($value_1 > $value_10 ? '1' : '0') . ($value_1 >= $value_10 ? '1' : '0'), ' ';
if ($value_1 < $value_10 || $value_1 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_10 && $value_1 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_10; $other_value = !($value_1 === $value_10); echo $compared_value + $other_value, "\n";
echo '1 11 ', ($value_1 == $value_11 ? '1' : '0') . ($value_1 != $value_11 ? '1' : '0') . ($value_1 === $value_11 ? '1' : '0') . ($value_1 !== $value_11 ? '1' : '0') . ($value_1 < $value_11 ? '1' : '0') . ($value_1 <= $value_11 ? '1' : '0') . ($value_1 > $value_11 ? '1' : '0') . ($value_1 >= $value_11 ? '1' : '0'), ' ';
if ($value_1 < $value_11 || $value_1 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_11 && $value_1 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_11; $other_value = !($value_1 === $value_11); echo $compared_value + $other_value, "\n";
echo '1 12 ', ($value_1 == $value_12 ? '1' : '0') . ($value_1 != $value_12 ? '1' : '0') . ($value_1 === $value_12 ? '1' : '0') . ($value_1 !== $value_12 ? '1' : '0') . ($value_1 < $value_12 ? '1' : '0') . ($value_1 <= $value_12 ? '1' : '0') . ($value_1 > $value_12 ? '1' : '0') . ($value_1 >= $value_12 ? '1' : '0'), ' ';
if ($value_1 < $value_12 || $value_1 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_12 && $value_1 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_12; $other_value = !($value_1 === $value_12); echo $compared_value + $other_value, "\n";
echo '1 13 ', ($value_1 == $value_13 ? '1' : '0') . ($value_1 != $value_13 ? '1' : '0') . ($value_1 === $value_13 ? '1' : '0') . ($value_1 !== $value_13 ? '1' : '0') . ($value_1 < $value_13 ? '1' : '0') . ($value_1 <= $value_13 ? '1' : '0') . ($value_1 > $value_13 ? '1' : '0') . ($value_1 >= $value_13 ? '1' : '0'), ' ';
if ($value_1 < $value_13 || $value_1 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_13 && $value_1 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_13; $other_value = !($value_1 === $value_13); echo $compared_value + $other_value, "\n";
echo '1 14 ', ($value_1 == $value_14 ? '1' : '0') . ($value_1 != $value_14 ? '1' : '0') . ($value_1 === $value_14 ? '1' : '0') . ($value_1 !== $value_14 ? '1' : '0') . ($value_1 < $value_14 ? '1' : '0') . ($value_1 <= $value_14 ? '1' : '0') . ($value_1 > $value_14 ? '1' : '0') . ($value_1 >= $value_14 ? '1' : '0'), ' ';
if ($value_1 < $value_14 || $value_1 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_14 && $value_1 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_14; $other_value = !($value_1 === $value_14); echo $compared_value + $other_value, "\n";
echo '1 15 ', ($value_1 == $value_15 ? '1' : '0') . ($value_1 != $value_15 ? '1' : '0') . ($value_1 === $value_15 ? '1' : '0') . ($value_1 !== $value_15 ? '1' : '0') . ($value_1 < $value_15 ? '1' : '0') . ($value_1 <= $value_15 ? '1' : '0') . ($value_1 > $value_15 ? '1' : '0') . ($value_1 >= $value_15 ? '1' : '0'), ' ';
if ($value_1 < $value_15 || $value_1 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_15 && $value_1 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_15; $other_value = !($value_1 === $value_15); echo $compared_value + $other_value, "\n";
echo '1 16 ', ($value_1 == $value_16 ? '1' : '0') . ($value_1 != $value_16 ? '1' : '0') . ($value_1 === $value_16 ? '1' : '0') . ($value_1 !== $value_16 ? '1' : '0') . ($value_1 < $value_16 ? '1' : '0') . ($value_1 <= $value_16 ? '1' : '0') . ($value_1 > $value_16 ? '1' : '0') . ($value_1 >= $value_16 ? '1' : '0'), ' ';
if ($value_1 < $value_16 || $value_1 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_16 && $value_1 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_16; $other_value = !($value_1 === $value_16); echo $compared_value + $other_value, "\n";
echo '1 17 ', ($value_1 == $value_17 ? '1' : '0') . ($value_1 != $value_17 ? '1' : '0') . ($value_1 === $value_17 ? '1' : '0') . ($value_1 !== $value_17 ? '1' : '0') . ($value_1 < $value_17 ? '1' : '0') . ($value_1 <= $value_17 ? '1' : '0') . ($value_1 > $value_17 ? '1' : '0') . ($value_1 >= $value_17 ? '1' : '0'), ' ';
if ($value_1 < $value_17 || $value_1 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_17 && $value_1 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_17; $other_value = !($value_1 === $value_17); echo $compared_value + $other_value, "\n";
echo '1 18 ', ($value_1 == $value_18 ? '1' : '0') . ($value_1 != $value_18 ? '1' : '0') . ($value_1 === $value_18 ? '1' : '0') . ($value_1 !== $value_18 ? '1' : '0') . ($value_1 < $value_18 ? '1' : '0') . ($value_1 <= $value_18 ? '1' : '0') . ($value_1 > $value_18 ? '1' : '0') . ($value_1 >= $value_18 ? '1' : '0'), ' ';
if ($value_1 < $value_18 || $value_1 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_18 && $value_1 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_18; $other_value = !($value_1 === $value_18); echo $compared_value + $other_value, "\n";
echo '1 19 ', ($value_1 == $value_19 ? '1' : '0') . ($value_1 != $value_19 ? '1' : '0') . ($value_1 === $value_19 ? '1' : '0') . ($value_1 !== $value_19 ? '1' : '0') . ($value_1 < $value_19 ? '1' : '0') . ($value_1 <= $value_19 ? '1' : '0') . ($value_1 > $value_19 ? '1' : '0') . ($value_1 >= $value_19 ? '1' : '0'), ' ';
if ($value_1 < $value_19 || $value_1 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_19 && $value_1 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_19; $other_value = !($value_1 === $value_19); echo $compared_value + $other_value, "\n";
echo '1 20 ', ($value_1 == $value_20 ? '1' : '0') . ($value_1 != $value_20 ? '1' : '0') . ($value_1 === $value_20 ? '1' : '0') . ($value_1 !== $value_20 ? '1' : '0') . ($value_1 < $value_20 ? '1' : '0') . ($value_1 <= $value_20 ? '1' : '0') . ($value_1 > $value_20 ? '1' : '0') . ($value_1 >= $value_20 ? '1' : '0'), ' ';
if ($value_1 < $value_20 || $value_1 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_20 && $value_1 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_20; $other_value = !($value_1 === $value_20); echo $compared_value + $other_value, "\n";
echo '1 21 ', ($value_1 == $value_21 ? '1' : '0') . ($value_1 != $value_21 ? '1' : '0') . ($value_1 === $value_21 ? '1' : '0') . ($value_1 !== $value_21 ? '1' : '0') . ($value_1 < $value_21 ? '1' : '0') . ($value_1 <= $value_21 ? '1' : '0') . ($value_1 > $value_21 ? '1' : '0') . ($value_1 >= $value_21 ? '1' : '0'), ' ';
if ($value_1 < $value_21 || $value_1 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_21 && $value_1 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_21; $other_value = !($value_1 === $value_21); echo $compared_value + $other_value, "\n";
echo '1 22 ', ($value_1 == $value_22 ? '1' : '0') . ($value_1 != $value_22 ? '1' : '0') . ($value_1 === $value_22 ? '1' : '0') . ($value_1 !== $value_22 ? '1' : '0') . ($value_1 < $value_22 ? '1' : '0') . ($value_1 <= $value_22 ? '1' : '0') . ($value_1 > $value_22 ? '1' : '0') . ($value_1 >= $value_22 ? '1' : '0'), ' ';
if ($value_1 < $value_22 || $value_1 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_1 >= $value_22 && $value_1 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_1 <= $value_22; $other_value = !($value_1 === $value_22); echo $compared_value + $other_value, "\n";
echo '2 0 ', ($value_2 == $value_0 ? '1' : '0') . ($value_2 != $value_0 ? '1' : '0') . ($value_2 === $value_0 ? '1' : '0') . ($value_2 !== $value_0 ? '1' : '0') . ($value_2 < $value_0 ? '1' : '0') . ($value_2 <= $value_0 ? '1' : '0') . ($value_2 > $value_0 ? '1' : '0') . ($value_2 >= $value_0 ? '1' : '0'), ' ';
if ($value_2 < $value_0 || $value_2 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_0 && $value_2 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_0; $other_value = !($value_2 === $value_0); echo $compared_value + $other_value, "\n";
echo '2 1 ', ($value_2 == $value_1 ? '1' : '0') . ($value_2 != $value_1 ? '1' : '0') . ($value_2 === $value_1 ? '1' : '0') . ($value_2 !== $value_1 ? '1' : '0') . ($value_2 < $value_1 ? '1' : '0') . ($value_2 <= $value_1 ? '1' : '0') . ($value_2 > $value_1 ? '1' : '0') . ($value_2 >= $value_1 ? '1' : '0'), ' ';
if ($value_2 < $value_1 || $value_2 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_1 && $value_2 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_1; $other_value = !($value_2 === $value_1); echo $compared_value + $other_value, "\n";
echo '2 2 ', ($value_2 == $value_2 ? '1' : '0') . ($value_2 != $value_2 ? '1' : '0') . ($value_2 === $value_2 ? '1' : '0') . ($value_2 !== $value_2 ? '1' : '0') . ($value_2 < $value_2 ? '1' : '0') . ($value_2 <= $value_2 ? '1' : '0') . ($value_2 > $value_2 ? '1' : '0') . ($value_2 >= $value_2 ? '1' : '0'), ' ';
if ($value_2 < $value_2 || $value_2 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_2 && $value_2 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_2; $other_value = !($value_2 === $value_2); echo $compared_value + $other_value, "\n";
echo '2 3 ', ($value_2 == $value_3 ? '1' : '0') . ($value_2 != $value_3 ? '1' : '0') . ($value_2 === $value_3 ? '1' : '0') . ($value_2 !== $value_3 ? '1' : '0') . ($value_2 < $value_3 ? '1' : '0') . ($value_2 <= $value_3 ? '1' : '0') . ($value_2 > $value_3 ? '1' : '0') . ($value_2 >= $value_3 ? '1' : '0'), ' ';
if ($value_2 < $value_3 || $value_2 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_3 && $value_2 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_3; $other_value = !($value_2 === $value_3); echo $compared_value + $other_value, "\n";
echo '2 4 ', ($value_2 == $value_4 ? '1' : '0') . ($value_2 != $value_4 ? '1' : '0') . ($value_2 === $value_4 ? '1' : '0') . ($value_2 !== $value_4 ? '1' : '0') . ($value_2 < $value_4 ? '1' : '0') . ($value_2 <= $value_4 ? '1' : '0') . ($value_2 > $value_4 ? '1' : '0') . ($value_2 >= $value_4 ? '1' : '0'), ' ';
if ($value_2 < $value_4 || $value_2 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_4 && $value_2 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_4; $other_value = !($value_2 === $value_4); echo $compared_value + $other_value, "\n";
echo '2 5 ', ($value_2 == $value_5 ? '1' : '0') . ($value_2 != $value_5 ? '1' : '0') . ($value_2 === $value_5 ? '1' : '0') . ($value_2 !== $value_5 ? '1' : '0') . ($value_2 < $value_5 ? '1' : '0') . ($value_2 <= $value_5 ? '1' : '0') . ($value_2 > $value_5 ? '1' : '0') . ($value_2 >= $value_5 ? '1' : '0'), ' ';
if ($value_2 < $value_5 || $value_2 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_5 && $value_2 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_5; $other_value = !($value_2 === $value_5); echo $compared_value + $other_value, "\n";
echo '2 6 ', ($value_2 == $value_6 ? '1' : '0') . ($value_2 != $value_6 ? '1' : '0') . ($value_2 === $value_6 ? '1' : '0') . ($value_2 !== $value_6 ? '1' : '0') . ($value_2 < $value_6 ? '1' : '0') . ($value_2 <= $value_6 ? '1' : '0') . ($value_2 > $value_6 ? '1' : '0') . ($value_2 >= $value_6 ? '1' : '0'), ' ';
if ($value_2 < $value_6 || $value_2 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_6 && $value_2 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_6; $other_value = !($value_2 === $value_6); echo $compared_value + $other_value, "\n";
echo '2 7 ', ($value_2 == $value_7 ? '1' : '0') . ($value_2 != $value_7 ? '1' : '0') . ($value_2 === $value_7 ? '1' : '0') . ($value_2 !== $value_7 ? '1' : '0') . ($value_2 < $value_7 ? '1' : '0') . ($value_2 <= $value_7 ? '1' : '0') . ($value_2 > $value_7 ? '1' : '0') . ($value_2 >= $value_7 ? '1' : '0'), ' ';
if ($value_2 < $value_7 || $value_2 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_7 && $value_2 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_7; $other_value = !($value_2 === $value_7); echo $compared_value + $other_value, "\n";
echo '2 8 ', ($value_2 == $value_8 ? '1' : '0') . ($value_2 != $value_8 ? '1' : '0') . ($value_2 === $value_8 ? '1' : '0') . ($value_2 !== $value_8 ? '1' : '0') . ($value_2 < $value_8 ? '1' : '0') . ($value_2 <= $value_8 ? '1' : '0') . ($value_2 > $value_8 ? '1' : '0') . ($value_2 >= $value_8 ? '1' : '0'), ' ';
if ($value_2 < $value_8 || $value_2 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_8 && $value_2 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_8; $other_value = !($value_2 === $value_8); echo $compared_value + $other_value, "\n";
echo '2 9 ', ($value_2 == $value_9 ? '1' : '0') . ($value_2 != $value_9 ? '1' : '0') . ($value_2 === $value_9 ? '1' : '0') . ($value_2 !== $value_9 ? '1' : '0') . ($value_2 < $value_9 ? '1' : '0') . ($value_2 <= $value_9 ? '1' : '0') . ($value_2 > $value_9 ? '1' : '0') . ($value_2 >= $value_9 ? '1' : '0'), ' ';
if ($value_2 < $value_9 || $value_2 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_9 && $value_2 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_9; $other_value = !($value_2 === $value_9); echo $compared_value + $other_value, "\n";
echo '2 10 ', ($value_2 == $value_10 ? '1' : '0') . ($value_2 != $value_10 ? '1' : '0') . ($value_2 === $value_10 ? '1' : '0') . ($value_2 !== $value_10 ? '1' : '0') . ($value_2 < $value_10 ? '1' : '0') . ($value_2 <= $value_10 ? '1' : '0') . ($value_2 > $value_10 ? '1' : '0') . ($value_2 >= $value_10 ? '1' : '0'), ' ';
if ($value_2 < $value_10 || $value_2 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_10 && $value_2 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_10; $other_value = !($value_2 === $value_10); echo $compared_value + $other_value, "\n";
echo '2 11 ', ($value_2 == $value_11 ? '1' : '0') . ($value_2 != $value_11 ? '1' : '0') . ($value_2 === $value_11 ? '1' : '0') . ($value_2 !== $value_11 ? '1' : '0') . ($value_2 < $value_11 ? '1' : '0') . ($value_2 <= $value_11 ? '1' : '0') . ($value_2 > $value_11 ? '1' : '0') . ($value_2 >= $value_11 ? '1' : '0'), ' ';
if ($value_2 < $value_11 || $value_2 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_11 && $value_2 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_11; $other_value = !($value_2 === $value_11); echo $compared_value + $other_value, "\n";
echo '2 12 ', ($value_2 == $value_12 ? '1' : '0') . ($value_2 != $value_12 ? '1' : '0') . ($value_2 === $value_12 ? '1' : '0') . ($value_2 !== $value_12 ? '1' : '0') . ($value_2 < $value_12 ? '1' : '0') . ($value_2 <= $value_12 ? '1' : '0') . ($value_2 > $value_12 ? '1' : '0') . ($value_2 >= $value_12 ? '1' : '0'), ' ';
if ($value_2 < $value_12 || $value_2 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_12 && $value_2 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_12; $other_value = !($value_2 === $value_12); echo $compared_value + $other_value, "\n";
echo '2 13 ', ($value_2 == $value_13 ? '1' : '0') . ($value_2 != $value_13 ? '1' : '0') . ($value_2 === $value_13 ? '1' : '0') . ($value_2 !== $value_13 ? '1' : '0') . ($value_2 < $value_13 ? '1' : '0') . ($value_2 <= $value_13 ? '1' : '0') . ($value_2 > $value_13 ? '1' : '0') . ($value_2 >= $value_13 ? '1' : '0'), ' ';
if ($value_2 < $value_13 || $value_2 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_13 && $value_2 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_13; $other_value = !($value_2 === $value_13); echo $compared_value + $other_value, "\n";
echo '2 14 ', ($value_2 == $value_14 ? '1' : '0') . ($value_2 != $value_14 ? '1' : '0') . ($value_2 === $value_14 ? '1' : '0') . ($value_2 !== $value_14 ? '1' : '0') . ($value_2 < $value_14 ? '1' : '0') . ($value_2 <= $value_14 ? '1' : '0') . ($value_2 > $value_14 ? '1' : '0') . ($value_2 >= $value_14 ? '1' : '0'), ' ';
if ($value_2 < $value_14 || $value_2 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_14 && $value_2 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_14; $other_value = !($value_2 === $value_14); echo $compared_value + $other_value, "\n";
echo '2 15 ', ($value_2 == $value_15 ? '1' : '0') . ($value_2 != $value_15 ? '1' : '0') . ($value_2 === $value_15 ? '1' : '0') . ($value_2 !== $value_15 ? '1' : '0') . ($value_2 < $value_15 ? '1' : '0') . ($value_2 <= $value_15 ? '1' : '0') . ($value_2 > $value_15 ? '1' : '0') . ($value_2 >= $value_15 ? '1' : '0'), ' ';
if ($value_2 < $value_15 || $value_2 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_15 && $value_2 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_15; $other_value = !($value_2 === $value_15); echo $compared_value + $other_value, "\n";
echo '2 16 ', ($value_2 == $value_16 ? '1' : '0') . ($value_2 != $value_16 ? '1' : '0') . ($value_2 === $value_16 ? '1' : '0') . ($value_2 !== $value_16 ? '1' : '0') . ($value_2 < $value_16 ? '1' : '0') . ($value_2 <= $value_16 ? '1' : '0') . ($value_2 > $value_16 ? '1' : '0') . ($value_2 >= $value_16 ? '1' : '0'), ' ';
if ($value_2 < $value_16 || $value_2 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_16 && $value_2 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_16; $other_value = !($value_2 === $value_16); echo $compared_value + $other_value, "\n";
echo '2 17 ', ($value_2 == $value_17 ? '1' : '0') . ($value_2 != $value_17 ? '1' : '0') . ($value_2 === $value_17 ? '1' : '0') . ($value_2 !== $value_17 ? '1' : '0') . ($value_2 < $value_17 ? '1' : '0') . ($value_2 <= $value_17 ? '1' : '0') . ($value_2 > $value_17 ? '1' : '0') . ($value_2 >= $value_17 ? '1' : '0'), ' ';
if ($value_2 < $value_17 || $value_2 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_17 && $value_2 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_17; $other_value = !($value_2 === $value_17); echo $compared_value + $other_value, "\n";
echo '2 18 ', ($value_2 == $value_18 ? '1' : '0') . ($value_2 != $value_18 ? '1' : '0') . ($value_2 === $value_18 ? '1' : '0') . ($value_2 !== $value_18 ? '1' : '0') . ($value_2 < $value_18 ? '1' : '0') . ($value_2 <= $value_18 ? '1' : '0') . ($value_2 > $value_18 ? '1' : '0') . ($value_2 >= $value_18 ? '1' : '0'), ' ';
if ($value_2 < $value_18 || $value_2 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_18 && $value_2 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_18; $other_value = !($value_2 === $value_18); echo $compared_value + $other_value, "\n";
echo '2 19 ', ($value_2 == $value_19 ? '1' : '0') . ($value_2 != $value_19 ? '1' : '0') . ($value_2 === $value_19 ? '1' : '0') . ($value_2 !== $value_19 ? '1' : '0') . ($value_2 < $value_19 ? '1' : '0') . ($value_2 <= $value_19 ? '1' : '0') . ($value_2 > $value_19 ? '1' : '0') . ($value_2 >= $value_19 ? '1' : '0'), ' ';
if ($value_2 < $value_19 || $value_2 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_19 && $value_2 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_19; $other_value = !($value_2 === $value_19); echo $compared_value + $other_value, "\n";
echo '2 20 ', ($value_2 == $value_20 ? '1' : '0') . ($value_2 != $value_20 ? '1' : '0') . ($value_2 === $value_20 ? '1' : '0') . ($value_2 !== $value_20 ? '1' : '0') . ($value_2 < $value_20 ? '1' : '0') . ($value_2 <= $value_20 ? '1' : '0') . ($value_2 > $value_20 ? '1' : '0') . ($value_2 >= $value_20 ? '1' : '0'), ' ';
if ($value_2 < $value_20 || $value_2 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_20 && $value_2 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_20; $other_value = !($value_2 === $value_20); echo $compared_value + $other_value, "\n";
echo '2 21 ', ($value_2 == $value_21 ? '1' : '0') . ($value_2 != $value_21 ? '1' : '0') . ($value_2 === $value_21 ? '1' : '0') . ($value_2 !== $value_21 ? '1' : '0') . ($value_2 < $value_21 ? '1' : '0') . ($value_2 <= $value_21 ? '1' : '0') . ($value_2 > $value_21 ? '1' : '0') . ($value_2 >= $value_21 ? '1' : '0'), ' ';
if ($value_2 < $value_21 || $value_2 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_21 && $value_2 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_21; $other_value = !($value_2 === $value_21); echo $compared_value + $other_value, "\n";
echo '2 22 ', ($value_2 == $value_22 ? '1' : '0') . ($value_2 != $value_22 ? '1' : '0') . ($value_2 === $value_22 ? '1' : '0') . ($value_2 !== $value_22 ? '1' : '0') . ($value_2 < $value_22 ? '1' : '0') . ($value_2 <= $value_22 ? '1' : '0') . ($value_2 > $value_22 ? '1' : '0') . ($value_2 >= $value_22 ? '1' : '0'), ' ';
if ($value_2 < $value_22 || $value_2 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_2 >= $value_22 && $value_2 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_2 <= $value_22; $other_value = !($value_2 === $value_22); echo $compared_value + $other_value, "\n";
echo '3 0 ', ($value_3 == $value_0 ? '1' : '0') . ($value_3 != $value_0 ? '1' : '0') . ($value_3 === $value_0 ? '1' : '0') . ($value_3 !== $value_0 ? '1' : '0') . ($value_3 < $value_0 ? '1' : '0') . ($value_3 <= $value_0 ? '1' : '0') . ($value_3 > $value_0 ? '1' : '0') . ($value_3 >= $value_0 ? '1' : '0'), ' ';
if ($value_3 < $value_0 || $value_3 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_0 && $value_3 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_0; $other_value = !($value_3 === $value_0); echo $compared_value + $other_value, "\n";
echo '3 1 ', ($value_3 == $value_1 ? '1' : '0') . ($value_3 != $value_1 ? '1' : '0') . ($value_3 === $value_1 ? '1' : '0') . ($value_3 !== $value_1 ? '1' : '0') . ($value_3 < $value_1 ? '1' : '0') . ($value_3 <= $value_1 ? '1' : '0') . ($value_3 > $value_1 ? '1' : '0') . ($value_3 >= $value_1 ? '1' : '0'), ' ';
if ($value_3 < $value_1 || $value_3 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_1 && $value_3 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_1; $other_value = !($value_3 === $value_1); echo $compared_value + $other_value, "\n";
echo '3 2 ', ($value_3 == $value_2 ? '1' : '0') . ($value_3 != $value_2 ? '1' : '0') . ($value_3 === $value_2 ? '1' : '0') . ($value_3 !== $value_2 ? '1' : '0') . ($value_3 < $value_2 ? '1' : '0') . ($value_3 <= $value_2 ? '1' : '0') . ($value_3 > $value_2 ? '1' : '0') . ($value_3 >= $value_2 ? '1' : '0'), ' ';
if ($value_3 < $value_2 || $value_3 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_2 && $value_3 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_2; $other_value = !($value_3 === $value_2); echo $compared_value + $other_value, "\n";
echo '3 3 ', ($value_3 == $value_3 ? '1' : '0') . ($value_3 != $value_3 ? '1' : '0') . ($value_3 === $value_3 ? '1' : '0') . ($value_3 !== $value_3 ? '1' : '0') . ($value_3 < $value_3 ? '1' : '0') . ($value_3 <= $value_3 ? '1' : '0') . ($value_3 > $value_3 ? '1' : '0') . ($value_3 >= $value_3 ? '1' : '0'), ' ';
if ($value_3 < $value_3 || $value_3 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_3 && $value_3 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_3; $other_value = !($value_3 === $value_3); echo $compared_value + $other_value, "\n";
echo '3 4 ', ($value_3 == $value_4 ? '1' : '0') . ($value_3 != $value_4 ? '1' : '0') . ($value_3 === $value_4 ? '1' : '0') . ($value_3 !== $value_4 ? '1' : '0') . ($value_3 < $value_4 ? '1' : '0') . ($value_3 <= $value_4 ? '1' : '0') . ($value_3 > $value_4 ? '1' : '0') . ($value_3 >= $value_4 ? '1' : '0'), ' ';
if ($value_3 < $value_4 || $value_3 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_4 && $value_3 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_4; $other_value = !($value_3 === $value_4); echo $compared_value + $other_value, "\n";
echo '3 5 ', ($value_3 == $value_5 ? '1' : '0') . ($value_3 != $value_5 ? '1' : '0') . ($value_3 === $value_5 ? '1' : '0') . ($value_3 !== $value_5 ? '1' : '0') . ($value_3 < $value_5 ? '1' : '0') . ($value_3 <= $value_5 ? '1' : '0') . ($value_3 > $value_5 ? '1' : '0') . ($value_3 >= $value_5 ? '1' : '0'), ' ';
if ($value_3 < $value_5 || $value_3 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_5 && $value_3 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_5; $other_value = !($value_3 === $value_5); echo $compared_value + $other_value, "\n";
echo '3 6 ', ($value_3 == $value_6 ? '1' : '0') . ($value_3 != $value_6 ? '1' : '0') . ($value_3 === $value_6 ? '1' : '0') . ($value_3 !== $value_6 ? '1' : '0') . ($value_3 < $value_6 ? '1' : '0') . ($value_3 <= $value_6 ? '1' : '0') . ($value_3 > $value_6 ? '1' : '0') . ($value_3 >= $value_6 ? '1' : '0'), ' ';
if ($value_3 < $value_6 || $value_3 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_6 && $value_3 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_6; $other_value = !($value_3 === $value_6); echo $compared_value + $other_value, "\n";
echo '3 7 ', ($value_3 == $value_7 ? '1' : '0') . ($value_3 != $value_7 ? '1' : '0') . ($value_3 === $value_7 ? '1' : '0') . ($value_3 !== $value_7 ? '1' : '0') . ($value_3 < $value_7 ? '1' : '0') . ($value_3 <= $value_7 ? '1' : '0') . ($value_3 > $value_7 ? '1' : '0') . ($value_3 >= $value_7 ? '1' : '0'), ' ';
if ($value_3 < $value_7 || $value_3 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_7 && $value_3 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_7; $other_value = !($value_3 === $value_7); echo $compared_value + $other_value, "\n";
echo '3 8 ', ($value_3 == $value_8 ? '1' : '0') . ($value_3 != $value_8 ? '1' : '0') . ($value_3 === $value_8 ? '1' : '0') . ($value_3 !== $value_8 ? '1' : '0') . ($value_3 < $value_8 ? '1' : '0') . ($value_3 <= $value_8 ? '1' : '0') . ($value_3 > $value_8 ? '1' : '0') . ($value_3 >= $value_8 ? '1' : '0'), ' ';
if ($value_3 < $value_8 || $value_3 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_8 && $value_3 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_8; $other_value = !($value_3 === $value_8); echo $compared_value + $other_value, "\n";
echo '3 9 ', ($value_3 == $value_9 ? '1' : '0') . ($value_3 != $value_9 ? '1' : '0') . ($value_3 === $value_9 ? '1' : '0') . ($value_3 !== $value_9 ? '1' : '0') . ($value_3 < $value_9 ? '1' : '0') . ($value_3 <= $value_9 ? '1' : '0') . ($value_3 > $value_9 ? '1' : '0') . ($value_3 >= $value_9 ? '1' : '0'), ' ';
if ($value_3 < $value_9 || $value_3 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_9 && $value_3 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_9; $other_value = !($value_3 === $value_9); echo $compared_value + $other_value, "\n";
echo '3 10 ', ($value_3 == $value_10 ? '1' : '0') . ($value_3 != $value_10 ? '1' : '0') . ($value_3 === $value_10 ? '1' : '0') . ($value_3 !== $value_10 ? '1' : '0') . ($value_3 < $value_10 ? '1' : '0') . ($value_3 <= $value_10 ? '1' : '0') . ($value_3 > $value_10 ? '1' : '0') . ($value_3 >= $value_10 ? '1' : '0'), ' ';
if ($value_3 < $value_10 || $value_3 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_10 && $value_3 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_10; $other_value = !($value_3 === $value_10); echo $compared_value + $other_value, "\n";
echo '3 11 ', ($value_3 == $value_11 ? '1' : '0') . ($value_3 != $value_11 ? '1' : '0') . ($value_3 === $value_11 ? '1' : '0') . ($value_3 !== $value_11 ? '1' : '0') . ($value_3 < $value_11 ? '1' : '0') . ($value_3 <= $value_11 ? '1' : '0') . ($value_3 > $value_11 ? '1' : '0') . ($value_3 >= $value_11 ? '1' : '0'), ' ';
if ($value_3 < $value_11 || $value_3 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_11 && $value_3 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_11; $other_value = !($value_3 === $value_11); echo $compared_value + $other_value, "\n";
echo '3 12 ', ($value_3 == $value_12 ? '1' : '0') . ($value_3 != $value_12 ? '1' : '0') . ($value_3 === $value_12 ? '1' : '0') . ($value_3 !== $value_12 ? '1' : '0') . ($value_3 < $value_12 ? '1' : '0') . ($value_3 <= $value_12 ? '1' : '0') . ($value_3 > $value_12 ? '1' : '0') . ($value_3 >= $value_12 ? '1' : '0'), ' ';
if ($value_3 < $value_12 || $value_3 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_12 && $value_3 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_12; $other_value = !($value_3 === $value_12); echo $compared_value + $other_value, "\n";
echo '3 13 ', ($value_3 == $value_13 ? '1' : '0') . ($value_3 != $value_13 ? '1' : '0') . ($value_3 === $value_13 ? '1' : '0') . ($value_3 !== $value_13 ? '1' : '0') . ($value_3 < $value_13 ? '1' : '0') . ($value_3 <= $value_13 ? '1' : '0') . ($value_3 > $value_13 ? '1' : '0') . ($value_3 >= $value_13 ? '1' : '0'), ' ';
if ($value_3 < $value_13 || $value_3 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_13 && $value_3 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_13; $other_value = !($value_3 === $value_13); echo $compared_value + $other_value, "\n";
echo '3 14 ', ($value_3 == $value_14 ? '1' : '0') . ($value_3 != $value_14 ? '1' : '0') . ($value_3 === $value_14 ? '1' : '0') . ($value_3 !== $value_14 ? '1' : '0') . ($value_3 < $value_14 ? '1' : '0') . ($value_3 <= $value_14 ? '1' : '0') . ($value_3 > $value_14 ? '1' : '0') . ($value_3 >= $value_14 ? '1' : '0'), ' ';
if ($value_3 < $value_14 || $value_3 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_14 && $value_3 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_14; $other_value = !($value_3 === $value_14); echo $compared_value + $other_value, "\n";
echo '3 15 ', ($value_3 == $value_15 ? '1' : '0') . ($value_3 != $value_15 ? '1' : '0') . ($value_3 === $value_15 ? '1' : '0') . ($value_3 !== $value_15 ? '1' : '0') . ($value_3 < $value_15 ? '1' : '0') . ($value_3 <= $value_15 ? '1' : '0') . ($value_3 > $value_15 ? '1' : '0') . ($value_3 >= $value_15 ? '1' : '0'), ' ';
if ($value_3 < $value_15 || $value_3 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_15 && $value_3 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_15; $other_value = !($value_3 === $value_15); echo $compared_value + $other_value, "\n";
echo '3 16 ', ($value_3 == $value_16 ? '1' : '0') . ($value_3 != $value_16 ? '1' : '0') . ($value_3 === $value_16 ? '1' : '0') . ($value_3 !== $value_16 ? '1' : '0') . ($value_3 < $value_16 ? '1' : '0') . ($value_3 <= $value_16 ? '1' : '0') . ($value_3 > $value_16 ? '1' : '0') . ($value_3 >= $value_16 ? '1' : '0'), ' ';
if ($value_3 < $value_16 || $value_3 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_16 && $value_3 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_16; $other_value = !($value_3 === $value_16); echo $compared_value + $other_value, "\n";
echo '3 17 ', ($value_3 == $value_17 ? '1' : '0') . ($value_3 != $value_17 ? '1' : '0') . ($value_3 === $value_17 ? '1' : '0') . ($value_3 !== $value_17 ? '1' : '0') . ($value_3 < $value_17 ? '1' : '0') . ($value_3 <= $value_17 ? '1' : '0') . ($value_3 > $value_17 ? '1' : '0') . ($value_3 >= $value_17 ? '1' : '0'), ' ';
if ($value_3 < $value_17 || $value_3 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_17 && $value_3 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_17; $other_value = !($value_3 === $value_17); echo $compared_value + $other_value, "\n";
echo '3 18 ', ($value_3 == $value_18 ? '1' : '0') . ($value_3 != $value_18 ? '1' : '0') . ($value_3 === $value_18 ? '1' : '0') . ($value_3 !== $value_18 ? '1' : '0') . ($value_3 < $value_18 ? '1' : '0') . ($value_3 <= $value_18 ? '1' : '0') . ($value_3 > $value_18 ? '1' : '0') . ($value_3 >= $value_18 ? '1' : '0'), ' ';
if ($value_3 < $value_18 || $value_3 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_18 && $value_3 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_18; $other_value = !($value_3 === $value_18); echo $compared_value + $other_value, "\n";
echo '3 19 ', ($value_3 == $value_19 ? '1' : '0') . ($value_3 != $value_19 ? '1' : '0') . ($value_3 === $value_19 ? '1' : '0') . ($value_3 !== $value_19 ? '1' : '0') . ($value_3 < $value_19 ? '1' : '0') . ($value_3 <= $value_19 ? '1' : '0') . ($value_3 > $value_19 ? '1' : '0') . ($value_3 >= $value_19 ? '1' : '0'), ' ';
if ($value_3 < $value_19 || $value_3 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_19 && $value_3 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_19; $other_value = !($value_3 === $value_19); echo $compared_value + $other_value, "\n";
echo '3 20 ', ($value_3 == $value_20 ? '1' : '0') . ($value_3 != $value_20 ? '1' : '0') . ($value_3 === $value_20 ? '1' : '0') . ($value_3 !== $value_20 ? '1' : '0') . ($value_3 < $value_20 ? '1' : '0') . ($value_3 <= $value_20 ? '1' : '0') . ($value_3 > $value_20 ? '1' : '0') . ($value_3 >= $value_20 ? '1' : '0'), ' ';
if ($value_3 < $value_20 || $value_3 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_20 && $value_3 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_20; $other_value = !($value_3 === $value_20); echo $compared_value + $other_value, "\n";
echo '3 21 ', ($value_3 == $value_21 ? '1' : '0') . ($value_3 != $value_21 ? '1' : '0') . ($value_3 === $value_21 ? '1' : '0') . ($value_3 !== $value_21 ? '1' : '0') . ($value_3 < $value_21 ? '1' : '0') . ($value_3 <= $value_21 ? '1' : '0') . ($value_3 > $value_21 ? '1' : '0') . ($value_3 >= $value_21 ? '1' : '0'), ' ';
if ($value_3 < $value_21 || $value_3 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_21 && $value_3 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_21; $other_value = !($value_3 === $value_21); echo $compared_value + $other_value, "\n";
echo '3 22 ', ($value_3 == $value_22 ? '1' : '0') . ($value_3 != $value_22 ? '1' : '0') . ($value_3 === $value_22 ? '1' : '0') . ($value_3 !== $value_22 ? '1' : '0') . ($value_3 < $value_22 ? '1' : '0') . ($value_3 <= $value_22 ? '1' : '0') . ($value_3 > $value_22 ? '1' : '0') . ($value_3 >= $value_22 ? '1' : '0'), ' ';
if ($value_3 < $value_22 || $value_3 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_3 >= $value_22 && $value_3 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_3 <= $value_22; $other_value = !($value_3 === $value_22); echo $compared_value + $other_value, "\n";
echo '4 0 ', ($value_4 == $value_0 ? '1' : '0') . ($value_4 != $value_0 ? '1' : '0') . ($value_4 === $value_0 ? '1' : '0') . ($value_4 !== $value_0 ? '1' : '0') . ($value_4 < $value_0 ? '1' : '0') . ($value_4 <= $value_0 ? '1' : '0') . ($value_4 > $value_0 ? '1' : '0') . ($value_4 >= $value_0 ? '1' : '0'), ' ';
if ($value_4 < $value_0 || $value_4 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_0 && $value_4 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_0; $other_value = !($value_4 === $value_0); echo $compared_value + $other_value, "\n";
echo '4 1 ', ($value_4 == $value_1 ? '1' : '0') . ($value_4 != $value_1 ? '1' : '0') . ($value_4 === $value_1 ? '1' : '0') . ($value_4 !== $value_1 ? '1' : '0') . ($value_4 < $value_1 ? '1' : '0') . ($value_4 <= $value_1 ? '1' : '0') . ($value_4 > $value_1 ? '1' : '0') . ($value_4 >= $value_1 ? '1' : '0'), ' ';
if ($value_4 < $value_1 || $value_4 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_1 && $value_4 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_1; $other_value = !($value_4 === $value_1); echo $compared_value + $other_value, "\n";
echo '4 2 ', ($value_4 == $value_2 ? '1' : '0') . ($value_4 != $value_2 ? '1' : '0') . ($value_4 === $value_2 ? '1' : '0') . ($value_4 !== $value_2 ? '1' : '0') . ($value_4 < $value_2 ? '1' : '0') . ($value_4 <= $value_2 ? '1' : '0') . ($value_4 > $value_2 ? '1' : '0') . ($value_4 >= $value_2 ? '1' : '0'), ' ';
if ($value_4 < $value_2 || $value_4 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_2 && $value_4 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_2; $other_value = !($value_4 === $value_2); echo $compared_value + $other_value, "\n";
echo '4 3 ', ($value_4 == $value_3 ? '1' : '0') . ($value_4 != $value_3 ? '1' : '0') . ($value_4 === $value_3 ? '1' : '0') . ($value_4 !== $value_3 ? '1' : '0') . ($value_4 < $value_3 ? '1' : '0') . ($value_4 <= $value_3 ? '1' : '0') . ($value_4 > $value_3 ? '1' : '0') . ($value_4 >= $value_3 ? '1' : '0'), ' ';
if ($value_4 < $value_3 || $value_4 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_3 && $value_4 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_3; $other_value = !($value_4 === $value_3); echo $compared_value + $other_value, "\n";
echo '4 4 ', ($value_4 == $value_4 ? '1' : '0') . ($value_4 != $value_4 ? '1' : '0') . ($value_4 === $value_4 ? '1' : '0') . ($value_4 !== $value_4 ? '1' : '0') . ($value_4 < $value_4 ? '1' : '0') . ($value_4 <= $value_4 ? '1' : '0') . ($value_4 > $value_4 ? '1' : '0') . ($value_4 >= $value_4 ? '1' : '0'), ' ';
if ($value_4 < $value_4 || $value_4 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_4 && $value_4 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_4; $other_value = !($value_4 === $value_4); echo $compared_value + $other_value, "\n";
echo '4 5 ', ($value_4 == $value_5 ? '1' : '0') . ($value_4 != $value_5 ? '1' : '0') . ($value_4 === $value_5 ? '1' : '0') . ($value_4 !== $value_5 ? '1' : '0') . ($value_4 < $value_5 ? '1' : '0') . ($value_4 <= $value_5 ? '1' : '0') . ($value_4 > $value_5 ? '1' : '0') . ($value_4 >= $value_5 ? '1' : '0'), ' ';
if ($value_4 < $value_5 || $value_4 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_5 && $value_4 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_5; $other_value = !($value_4 === $value_5); echo $compared_value + $other_value, "\n";
echo '4 6 ', ($value_4 == $value_6 ? '1' : '0') . ($value_4 != $value_6 ? '1' : '0') . ($value_4 === $value_6 ? '1' : '0') . ($value_4 !== $value_6 ? '1' : '0') . ($value_4 < $value_6 ? '1' : '0') . ($value_4 <= $value_6 ? '1' : '0') . ($value_4 > $value_6 ? '1' : '0') . ($value_4 >= $value_6 ? '1' : '0'), ' ';
if ($value_4 < $value_6 || $value_4 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_6 && $value_4 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_6; $other_value = !($value_4 === $value_6); echo $compared_value + $other_value, "\n";
echo '4 7 ', ($value_4 == $value_7 ? '1' : '0') . ($value_4 != $value_7 ? '1' : '0') . ($value_4 === $value_7 ? '1' : '0') . ($value_4 !== $value_7 ? '1' : '0') . ($value_4 < $value_7 ? '1' : '0') . ($value_4 <= $value_7 ? '1' : '0') . ($value_4 > $value_7 ? '1' : '0') . ($value_4 >= $value_7 ? '1' : '0'), ' ';
if ($value_4 < $value_7 || $value_4 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_7 && $value_4 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_7; $other_value = !($value_4 === $value_7); echo $compared_value + $other_value, "\n";
echo '4 8 ', ($value_4 == $value_8 ? '1' : '0') . ($value_4 != $value_8 ? '1' : '0') . ($value_4 === $value_8 ? '1' : '0') . ($value_4 !== $value_8 ? '1' : '0') . ($value_4 < $value_8 ? '1' : '0') . ($value_4 <= $value_8 ? '1' : '0') . ($value_4 > $value_8 ? '1' : '0') . ($value_4 >= $value_8 ? '1' : '0'), ' ';
if ($value_4 < $value_8 || $value_4 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_8 && $value_4 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_8; $other_value = !($value_4 === $value_8); echo $compared_value + $other_value, "\n";
echo '4 9 ', ($value_4 == $value_9 ? '1' : '0') . ($value_4 != $value_9 ? '1' : '0') . ($value_4 === $value_9 ? '1' : '0') . ($value_4 !== $value_9 ? '1' : '0') . ($value_4 < $value_9 ? '1' : '0') . ($value_4 <= $value_9 ? '1' : '0') . ($value_4 > $value_9 ? '1' : '0') . ($value_4 >= $value_9 ? '1' : '0'), ' ';
if ($value_4 < $value_9 || $value_4 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_9 && $value_4 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_9; $other_value = !($value_4 === $value_9); echo $compared_value + $other_value, "\n";
echo '4 10 ', ($value_4 == $value_10 ? '1' : '0') . ($value_4 != $value_10 ? '1' : '0') . ($value_4 === $value_10 ? '1' : '0') . ($value_4 !== $value_10 ? '1' : '0') . ($value_4 < $value_10 ? '1' : '0') . ($value_4 <= $value_10 ? '1' : '0') . ($value_4 > $value_10 ? '1' : '0') . ($value_4 >= $value_10 ? '1' : '0'), ' ';
if ($value_4 < $value_10 || $value_4 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_10 && $value_4 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_10; $other_value = !($value_4 === $value_10); echo $compared_value + $other_value, "\n";
echo '4 11 ', ($value_4 == $value_11 ? '1' : '0') . ($value_4 != $value_11 ? '1' : '0') . ($value_4 === $value_11 ? '1' : '0') . ($value_4 !== $value_11 ? '1' : '0') . ($value_4 < $value_11 ? '1' : '0') . ($value_4 <= $value_11 ? '1' : '0') . ($value_4 > $value_11 ? '1' : '0') . ($value_4 >= $value_11 ? '1' : '0'), ' ';
if ($value_4 < $value_11 || $value_4 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_11 && $value_4 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_11; $other_value = !($value_4 === $value_11); echo $compared_value + $other_value, "\n";
echo '4 12 ', ($value_4 == $value_12 ? '1' : '0') . ($value_4 != $value_12 ? '1' : '0') . ($value_4 === $value_12 ? '1' : '0') . ($value_4 !== $value_12 ? '1' : '0') . ($value_4 < $value_12 ? '1' : '0') . ($value_4 <= $value_12 ? '1' : '0') . ($value_4 > $value_12 ? '1' : '0') . ($value_4 >= $value_12 ? '1' : '0'), ' ';
if ($value_4 < $value_12 || $value_4 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_12 && $value_4 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_12; $other_value = !($value_4 === $value_12); echo $compared_value + $other_value, "\n";
echo '4 13 ', ($value_4 == $value_13 ? '1' : '0') . ($value_4 != $value_13 ? '1' : '0') . ($value_4 === $value_13 ? '1' : '0') . ($value_4 !== $value_13 ? '1' : '0') . ($value_4 < $value_13 ? '1' : '0') . ($value_4 <= $value_13 ? '1' : '0') . ($value_4 > $value_13 ? '1' : '0') . ($value_4 >= $value_13 ? '1' : '0'), ' ';
if ($value_4 < $value_13 || $value_4 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_13 && $value_4 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_13; $other_value = !($value_4 === $value_13); echo $compared_value + $other_value, "\n";
echo '4 14 ', ($value_4 == $value_14 ? '1' : '0') . ($value_4 != $value_14 ? '1' : '0') . ($value_4 === $value_14 ? '1' : '0') . ($value_4 !== $value_14 ? '1' : '0') . ($value_4 < $value_14 ? '1' : '0') . ($value_4 <= $value_14 ? '1' : '0') . ($value_4 > $value_14 ? '1' : '0') . ($value_4 >= $value_14 ? '1' : '0'), ' ';
if ($value_4 < $value_14 || $value_4 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_14 && $value_4 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_14; $other_value = !($value_4 === $value_14); echo $compared_value + $other_value, "\n";
echo '4 15 ', ($value_4 == $value_15 ? '1' : '0') . ($value_4 != $value_15 ? '1' : '0') . ($value_4 === $value_15 ? '1' : '0') . ($value_4 !== $value_15 ? '1' : '0') . ($value_4 < $value_15 ? '1' : '0') . ($value_4 <= $value_15 ? '1' : '0') . ($value_4 > $value_15 ? '1' : '0') . ($value_4 >= $value_15 ? '1' : '0'), ' ';
if ($value_4 < $value_15 || $value_4 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_15 && $value_4 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_15; $other_value = !($value_4 === $value_15); echo $compared_value + $other_value, "\n";
echo '4 16 ', ($value_4 == $value_16 ? '1' : '0') . ($value_4 != $value_16 ? '1' : '0') . ($value_4 === $value_16 ? '1' : '0') . ($value_4 !== $value_16 ? '1' : '0') . ($value_4 < $value_16 ? '1' : '0') . ($value_4 <= $value_16 ? '1' : '0') . ($value_4 > $value_16 ? '1' : '0') . ($value_4 >= $value_16 ? '1' : '0'), ' ';
if ($value_4 < $value_16 || $value_4 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_16 && $value_4 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_16; $other_value = !($value_4 === $value_16); echo $compared_value + $other_value, "\n";
echo '4 17 ', ($value_4 == $value_17 ? '1' : '0') . ($value_4 != $value_17 ? '1' : '0') . ($value_4 === $value_17 ? '1' : '0') . ($value_4 !== $value_17 ? '1' : '0') . ($value_4 < $value_17 ? '1' : '0') . ($value_4 <= $value_17 ? '1' : '0') . ($value_4 > $value_17 ? '1' : '0') . ($value_4 >= $value_17 ? '1' : '0'), ' ';
if ($value_4 < $value_17 || $value_4 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_17 && $value_4 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_17; $other_value = !($value_4 === $value_17); echo $compared_value + $other_value, "\n";
echo '4 18 ', ($value_4 == $value_18 ? '1' : '0') . ($value_4 != $value_18 ? '1' : '0') . ($value_4 === $value_18 ? '1' : '0') . ($value_4 !== $value_18 ? '1' : '0') . ($value_4 < $value_18 ? '1' : '0') . ($value_4 <= $value_18 ? '1' : '0') . ($value_4 > $value_18 ? '1' : '0') . ($value_4 >= $value_18 ? '1' : '0'), ' ';
if ($value_4 < $value_18 || $value_4 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_18 && $value_4 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_18; $other_value = !($value_4 === $value_18); echo $compared_value + $other_value, "\n";
echo '4 19 ', ($value_4 == $value_19 ? '1' : '0') . ($value_4 != $value_19 ? '1' : '0') . ($value_4 === $value_19 ? '1' : '0') . ($value_4 !== $value_19 ? '1' : '0') . ($value_4 < $value_19 ? '1' : '0') . ($value_4 <= $value_19 ? '1' : '0') . ($value_4 > $value_19 ? '1' : '0') . ($value_4 >= $value_19 ? '1' : '0'), ' ';
if ($value_4 < $value_19 || $value_4 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_19 && $value_4 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_19; $other_value = !($value_4 === $value_19); echo $compared_value + $other_value, "\n";
echo '4 20 ', ($value_4 == $value_20 ? '1' : '0') . ($value_4 != $value_20 ? '1' : '0') . ($value_4 === $value_20 ? '1' : '0') . ($value_4 !== $value_20 ? '1' : '0') . ($value_4 < $value_20 ? '1' : '0') . ($value_4 <= $value_20 ? '1' : '0') . ($value_4 > $value_20 ? '1' : '0') . ($value_4 >= $value_20 ? '1' : '0'), ' ';
if ($value_4 < $value_20 || $value_4 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_20 && $value_4 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_20; $other_value = !($value_4 === $value_20); echo $compared_value + $other_value, "\n";
echo '4 21 ', ($value_4 == $value_21 ? '1' : '0') . ($value_4 != $value_21 ? '1' : '0') . ($value_4 === $value_21 ? '1' : '0') . ($value_4 !== $value_21 ? '1' : '0') . ($value_4 < $value_21 ? '1' : '0') . ($value_4 <= $value_21 ? '1' : '0') . ($value_4 > $value_21 ? '1' : '0') . ($value_4 >= $value_21 ? '1' : '0'), ' ';
if ($value_4 < $value_21 || $value_4 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_21 && $value_4 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_21; $other_value = !($value_4 === $value_21); echo $compared_value + $other_value, "\n";
echo '4 22 ', ($value_4 == $value_22 ? '1' : '0') . ($value_4 != $value_22 ? '1' : '0') . ($value_4 === $value_22 ? '1' : '0') . ($value_4 !== $value_22 ? '1' : '0') . ($value_4 < $value_22 ? '1' : '0') . ($value_4 <= $value_22 ? '1' : '0') . ($value_4 > $value_22 ? '1' : '0') . ($value_4 >= $value_22 ? '1' : '0'), ' ';
if ($value_4 < $value_22 || $value_4 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_4 >= $value_22 && $value_4 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_4 <= $value_22; $other_value = !($value_4 === $value_22); echo $compared_value + $other_value, "\n";
echo '5 0 ', ($value_5 == $value_0 ? '1' : '0') . ($value_5 != $value_0 ? '1' : '0') . ($value_5 === $value_0 ? '1' : '0') . ($value_5 !== $value_0 ? '1' : '0') . ($value_5 < $value_0 ? '1' : '0') . ($value_5 <= $value_0 ? '1' : '0') . ($value_5 > $value_0 ? '1' : '0') . ($value_5 >= $value_0 ? '1' : '0'), ' ';
if ($value_5 < $value_0 || $value_5 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_0 && $value_5 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_0; $other_value = !($value_5 === $value_0); echo $compared_value + $other_value, "\n";
echo '5 1 ', ($value_5 == $value_1 ? '1' : '0') . ($value_5 != $value_1 ? '1' : '0') . ($value_5 === $value_1 ? '1' : '0') . ($value_5 !== $value_1 ? '1' : '0') . ($value_5 < $value_1 ? '1' : '0') . ($value_5 <= $value_1 ? '1' : '0') . ($value_5 > $value_1 ? '1' : '0') . ($value_5 >= $value_1 ? '1' : '0'), ' ';
if ($value_5 < $value_1 || $value_5 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_1 && $value_5 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_1; $other_value = !($value_5 === $value_1); echo $compared_value + $other_value, "\n";
echo '5 2 ', ($value_5 == $value_2 ? '1' : '0') . ($value_5 != $value_2 ? '1' : '0') . ($value_5 === $value_2 ? '1' : '0') . ($value_5 !== $value_2 ? '1' : '0') . ($value_5 < $value_2 ? '1' : '0') . ($value_5 <= $value_2 ? '1' : '0') . ($value_5 > $value_2 ? '1' : '0') . ($value_5 >= $value_2 ? '1' : '0'), ' ';
if ($value_5 < $value_2 || $value_5 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_2 && $value_5 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_2; $other_value = !($value_5 === $value_2); echo $compared_value + $other_value, "\n";
echo '5 3 ', ($value_5 == $value_3 ? '1' : '0') . ($value_5 != $value_3 ? '1' : '0') . ($value_5 === $value_3 ? '1' : '0') . ($value_5 !== $value_3 ? '1' : '0') . ($value_5 < $value_3 ? '1' : '0') . ($value_5 <= $value_3 ? '1' : '0') . ($value_5 > $value_3 ? '1' : '0') . ($value_5 >= $value_3 ? '1' : '0'), ' ';
if ($value_5 < $value_3 || $value_5 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_3 && $value_5 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_3; $other_value = !($value_5 === $value_3); echo $compared_value + $other_value, "\n";
echo '5 4 ', ($value_5 == $value_4 ? '1' : '0') . ($value_5 != $value_4 ? '1' : '0') . ($value_5 === $value_4 ? '1' : '0') . ($value_5 !== $value_4 ? '1' : '0') . ($value_5 < $value_4 ? '1' : '0') . ($value_5 <= $value_4 ? '1' : '0') . ($value_5 > $value_4 ? '1' : '0') . ($value_5 >= $value_4 ? '1' : '0'), ' ';
if ($value_5 < $value_4 || $value_5 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_4 && $value_5 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_4; $other_value = !($value_5 === $value_4); echo $compared_value + $other_value, "\n";
echo '5 5 ', ($value_5 == $value_5 ? '1' : '0') . ($value_5 != $value_5 ? '1' : '0') . ($value_5 === $value_5 ? '1' : '0') . ($value_5 !== $value_5 ? '1' : '0') . ($value_5 < $value_5 ? '1' : '0') . ($value_5 <= $value_5 ? '1' : '0') . ($value_5 > $value_5 ? '1' : '0') . ($value_5 >= $value_5 ? '1' : '0'), ' ';
if ($value_5 < $value_5 || $value_5 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_5 && $value_5 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_5; $other_value = !($value_5 === $value_5); echo $compared_value + $other_value, "\n";
echo '5 6 ', ($value_5 == $value_6 ? '1' : '0') . ($value_5 != $value_6 ? '1' : '0') . ($value_5 === $value_6 ? '1' : '0') . ($value_5 !== $value_6 ? '1' : '0') . ($value_5 < $value_6 ? '1' : '0') . ($value_5 <= $value_6 ? '1' : '0') . ($value_5 > $value_6 ? '1' : '0') . ($value_5 >= $value_6 ? '1' : '0'), ' ';
if ($value_5 < $value_6 || $value_5 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_6 && $value_5 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_6; $other_value = !($value_5 === $value_6); echo $compared_value + $other_value, "\n";
echo '5 7 ', ($value_5 == $value_7 ? '1' : '0') . ($value_5 != $value_7 ? '1' : '0') . ($value_5 === $value_7 ? '1' : '0') . ($value_5 !== $value_7 ? '1' : '0') . ($value_5 < $value_7 ? '1' : '0') . ($value_5 <= $value_7 ? '1' : '0') . ($value_5 > $value_7 ? '1' : '0') . ($value_5 >= $value_7 ? '1' : '0'), ' ';
if ($value_5 < $value_7 || $value_5 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_7 && $value_5 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_7; $other_value = !($value_5 === $value_7); echo $compared_value + $other_value, "\n";
echo '5 8 ', ($value_5 == $value_8 ? '1' : '0') . ($value_5 != $value_8 ? '1' : '0') . ($value_5 === $value_8 ? '1' : '0') . ($value_5 !== $value_8 ? '1' : '0') . ($value_5 < $value_8 ? '1' : '0') . ($value_5 <= $value_8 ? '1' : '0') . ($value_5 > $value_8 ? '1' : '0') . ($value_5 >= $value_8 ? '1' : '0'), ' ';
if ($value_5 < $value_8 || $value_5 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_8 && $value_5 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_8; $other_value = !($value_5 === $value_8); echo $compared_value + $other_value, "\n";
echo '5 9 ', ($value_5 == $value_9 ? '1' : '0') . ($value_5 != $value_9 ? '1' : '0') . ($value_5 === $value_9 ? '1' : '0') . ($value_5 !== $value_9 ? '1' : '0') . ($value_5 < $value_9 ? '1' : '0') . ($value_5 <= $value_9 ? '1' : '0') . ($value_5 > $value_9 ? '1' : '0') . ($value_5 >= $value_9 ? '1' : '0'), ' ';
if ($value_5 < $value_9 || $value_5 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_9 && $value_5 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_9; $other_value = !($value_5 === $value_9); echo $compared_value + $other_value, "\n";
echo '5 10 ', ($value_5 == $value_10 ? '1' : '0') . ($value_5 != $value_10 ? '1' : '0') . ($value_5 === $value_10 ? '1' : '0') . ($value_5 !== $value_10 ? '1' : '0') . ($value_5 < $value_10 ? '1' : '0') . ($value_5 <= $value_10 ? '1' : '0') . ($value_5 > $value_10 ? '1' : '0') . ($value_5 >= $value_10 ? '1' : '0'), ' ';
if ($value_5 < $value_10 || $value_5 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_10 && $value_5 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_10; $other_value = !($value_5 === $value_10); echo $compared_value + $other_value, "\n";
echo '5 11 ', ($value_5 == $value_11 ? '1' : '0') . ($value_5 != $value_11 ? '1' : '0') . ($value_5 === $value_11 ? '1' : '0') . ($value_5 !== $value_11 ? '1' : '0') . ($value_5 < $value_11 ? '1' : '0') . ($value_5 <= $value_11 ? '1' : '0') . ($value_5 > $value_11 ? '1' : '0') . ($value_5 >= $value_11 ? '1' : '0'), ' ';
if ($value_5 < $value_11 || $value_5 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_11 && $value_5 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_11; $other_value = !($value_5 === $value_11); echo $compared_value + $other_value, "\n";
echo '5 12 ', ($value_5 == $value_12 ? '1' : '0') . ($value_5 != $value_12 ? '1' : '0') . ($value_5 === $value_12 ? '1' : '0') . ($value_5 !== $value_12 ? '1' : '0') . ($value_5 < $value_12 ? '1' : '0') . ($value_5 <= $value_12 ? '1' : '0') . ($value_5 > $value_12 ? '1' : '0') . ($value_5 >= $value_12 ? '1' : '0'), ' ';
if ($value_5 < $value_12 || $value_5 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_12 && $value_5 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_12; $other_value = !($value_5 === $value_12); echo $compared_value + $other_value, "\n";
echo '5 13 ', ($value_5 == $value_13 ? '1' : '0') . ($value_5 != $value_13 ? '1' : '0') . ($value_5 === $value_13 ? '1' : '0') . ($value_5 !== $value_13 ? '1' : '0') . ($value_5 < $value_13 ? '1' : '0') . ($value_5 <= $value_13 ? '1' : '0') . ($value_5 > $value_13 ? '1' : '0') . ($value_5 >= $value_13 ? '1' : '0'), ' ';
if ($value_5 < $value_13 || $value_5 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_13 && $value_5 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_13; $other_value = !($value_5 === $value_13); echo $compared_value + $other_value, "\n";
echo '5 14 ', ($value_5 == $value_14 ? '1' : '0') . ($value_5 != $value_14 ? '1' : '0') . ($value_5 === $value_14 ? '1' : '0') . ($value_5 !== $value_14 ? '1' : '0') . ($value_5 < $value_14 ? '1' : '0') . ($value_5 <= $value_14 ? '1' : '0') . ($value_5 > $value_14 ? '1' : '0') . ($value_5 >= $value_14 ? '1' : '0'), ' ';
if ($value_5 < $value_14 || $value_5 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_14 && $value_5 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_14; $other_value = !($value_5 === $value_14); echo $compared_value + $other_value, "\n";
echo '5 15 ', ($value_5 == $value_15 ? '1' : '0') . ($value_5 != $value_15 ? '1' : '0') . ($value_5 === $value_15 ? '1' : '0') . ($value_5 !== $value_15 ? '1' : '0') . ($value_5 < $value_15 ? '1' : '0') . ($value_5 <= $value_15 ? '1' : '0') . ($value_5 > $value_15 ? '1' : '0') . ($value_5 >= $value_15 ? '1' : '0'), ' ';
if ($value_5 < $value_15 || $value_5 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_15 && $value_5 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_15; $other_value = !($value_5 === $value_15); echo $compared_value + $other_value, "\n";
echo '5 16 ', ($value_5 == $value_16 ? '1' : '0') . ($value_5 != $value_16 ? '1' : '0') . ($value_5 === $value_16 ? '1' : '0') . ($value_5 !== $value_16 ? '1' : '0') . ($value_5 < $value_16 ? '1' : '0') . ($value_5 <= $value_16 ? '1' : '0') . ($value_5 > $value_16 ? '1' : '0') . ($value_5 >= $value_16 ? '1' : '0'), ' ';
if ($value_5 < $value_16 || $value_5 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_16 && $value_5 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_16; $other_value = !($value_5 === $value_16); echo $compared_value + $other_value, "\n";
echo '5 17 ', ($value_5 == $value_17 ? '1' : '0') . ($value_5 != $value_17 ? '1' : '0') . ($value_5 === $value_17 ? '1' : '0') . ($value_5 !== $value_17 ? '1' : '0') . ($value_5 < $value_17 ? '1' : '0') . ($value_5 <= $value_17 ? '1' : '0') . ($value_5 > $value_17 ? '1' : '0') . ($value_5 >= $value_17 ? '1' : '0'), ' ';
if ($value_5 < $value_17 || $value_5 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_17 && $value_5 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_17; $other_value = !($value_5 === $value_17); echo $compared_value + $other_value, "\n";
echo '5 18 ', ($value_5 == $value_18 ? '1' : '0') . ($value_5 != $value_18 ? '1' : '0') . ($value_5 === $value_18 ? '1' : '0') . ($value_5 !== $value_18 ? '1' : '0') . ($value_5 < $value_18 ? '1' : '0') . ($value_5 <= $value_18 ? '1' : '0') . ($value_5 > $value_18 ? '1' : '0') . ($value_5 >= $value_18 ? '1' : '0'), ' ';
if ($value_5 < $value_18 || $value_5 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_18 && $value_5 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_18; $other_value = !($value_5 === $value_18); echo $compared_value + $other_value, "\n";
echo '5 19 ', ($value_5 == $value_19 ? '1' : '0') . ($value_5 != $value_19 ? '1' : '0') . ($value_5 === $value_19 ? '1' : '0') . ($value_5 !== $value_19 ? '1' : '0') . ($value_5 < $value_19 ? '1' : '0') . ($value_5 <= $value_19 ? '1' : '0') . ($value_5 > $value_19 ? '1' : '0') . ($value_5 >= $value_19 ? '1' : '0'), ' ';
if ($value_5 < $value_19 || $value_5 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_19 && $value_5 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_19; $other_value = !($value_5 === $value_19); echo $compared_value + $other_value, "\n";
echo '5 20 ', ($value_5 == $value_20 ? '1' : '0') . ($value_5 != $value_20 ? '1' : '0') . ($value_5 === $value_20 ? '1' : '0') . ($value_5 !== $value_20 ? '1' : '0') . ($value_5 < $value_20 ? '1' : '0') . ($value_5 <= $value_20 ? '1' : '0') . ($value_5 > $value_20 ? '1' : '0') . ($value_5 >= $value_20 ? '1' : '0'), ' ';
if ($value_5 < $value_20 || $value_5 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_20 && $value_5 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_20; $other_value = !($value_5 === $value_20); echo $compared_value + $other_value, "\n";
echo '5 21 ', ($value_5 == $value_21 ? '1' : '0') . ($value_5 != $value_21 ? '1' : '0') . ($value_5 === $value_21 ? '1' : '0') . ($value_5 !== $value_21 ? '1' : '0') . ($value_5 < $value_21 ? '1' : '0') . ($value_5 <= $value_21 ? '1' : '0') . ($value_5 > $value_21 ? '1' : '0') . ($value_5 >= $value_21 ? '1' : '0'), ' ';
if ($value_5 < $value_21 || $value_5 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_21 && $value_5 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_21; $other_value = !($value_5 === $value_21); echo $compared_value + $other_value, "\n";
echo '5 22 ', ($value_5 == $value_22 ? '1' : '0') . ($value_5 != $value_22 ? '1' : '0') . ($value_5 === $value_22 ? '1' : '0') . ($value_5 !== $value_22 ? '1' : '0') . ($value_5 < $value_22 ? '1' : '0') . ($value_5 <= $value_22 ? '1' : '0') . ($value_5 > $value_22 ? '1' : '0') . ($value_5 >= $value_22 ? '1' : '0'), ' ';
if ($value_5 < $value_22 || $value_5 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_5 >= $value_22 && $value_5 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_5 <= $value_22; $other_value = !($value_5 === $value_22); echo $compared_value + $other_value, "\n";
echo '6 0 ', ($value_6 == $value_0 ? '1' : '0') . ($value_6 != $value_0 ? '1' : '0') . ($value_6 === $value_0 ? '1' : '0') . ($value_6 !== $value_0 ? '1' : '0') . ($value_6 < $value_0 ? '1' : '0') . ($value_6 <= $value_0 ? '1' : '0') . ($value_6 > $value_0 ? '1' : '0') . ($value_6 >= $value_0 ? '1' : '0'), ' ';
if ($value_6 < $value_0 || $value_6 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_0 && $value_6 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_0; $other_value = !($value_6 === $value_0); echo $compared_value + $other_value, "\n";
echo '6 1 ', ($value_6 == $value_1 ? '1' : '0') . ($value_6 != $value_1 ? '1' : '0') . ($value_6 === $value_1 ? '1' : '0') . ($value_6 !== $value_1 ? '1' : '0') . ($value_6 < $value_1 ? '1' : '0') . ($value_6 <= $value_1 ? '1' : '0') . ($value_6 > $value_1 ? '1' : '0') . ($value_6 >= $value_1 ? '1' : '0'), ' ';
if ($value_6 < $value_1 || $value_6 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_1 && $value_6 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_1; $other_value = !($value_6 === $value_1); echo $compared_value + $other_value, "\n";
echo '6 2 ', ($value_6 == $value_2 ? '1' : '0') . ($value_6 != $value_2 ? '1' : '0') . ($value_6 === $value_2 ? '1' : '0') . ($value_6 !== $value_2 ? '1' : '0') . ($value_6 < $value_2 ? '1' : '0') . ($value_6 <= $value_2 ? '1' : '0') . ($value_6 > $value_2 ? '1' : '0') . ($value_6 >= $value_2 ? '1' : '0'), ' ';
if ($value_6 < $value_2 || $value_6 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_2 && $value_6 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_2; $other_value = !($value_6 === $value_2); echo $compared_value + $other_value, "\n";
echo '6 3 ', ($value_6 == $value_3 ? '1' : '0') . ($value_6 != $value_3 ? '1' : '0') . ($value_6 === $value_3 ? '1' : '0') . ($value_6 !== $value_3 ? '1' : '0') . ($value_6 < $value_3 ? '1' : '0') . ($value_6 <= $value_3 ? '1' : '0') . ($value_6 > $value_3 ? '1' : '0') . ($value_6 >= $value_3 ? '1' : '0'), ' ';
if ($value_6 < $value_3 || $value_6 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_3 && $value_6 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_3; $other_value = !($value_6 === $value_3); echo $compared_value + $other_value, "\n";
echo '6 4 ', ($value_6 == $value_4 ? '1' : '0') . ($value_6 != $value_4 ? '1' : '0') . ($value_6 === $value_4 ? '1' : '0') . ($value_6 !== $value_4 ? '1' : '0') . ($value_6 < $value_4 ? '1' : '0') . ($value_6 <= $value_4 ? '1' : '0') . ($value_6 > $value_4 ? '1' : '0') . ($value_6 >= $value_4 ? '1' : '0'), ' ';
if ($value_6 < $value_4 || $value_6 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_4 && $value_6 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_4; $other_value = !($value_6 === $value_4); echo $compared_value + $other_value, "\n";
echo '6 5 ', ($value_6 == $value_5 ? '1' : '0') . ($value_6 != $value_5 ? '1' : '0') . ($value_6 === $value_5 ? '1' : '0') . ($value_6 !== $value_5 ? '1' : '0') . ($value_6 < $value_5 ? '1' : '0') . ($value_6 <= $value_5 ? '1' : '0') . ($value_6 > $value_5 ? '1' : '0') . ($value_6 >= $value_5 ? '1' : '0'), ' ';
if ($value_6 < $value_5 || $value_6 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_5 && $value_6 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_5; $other_value = !($value_6 === $value_5); echo $compared_value + $other_value, "\n";
echo '6 6 ', ($value_6 == $value_6 ? '1' : '0') . ($value_6 != $value_6 ? '1' : '0') . ($value_6 === $value_6 ? '1' : '0') . ($value_6 !== $value_6 ? '1' : '0') . ($value_6 < $value_6 ? '1' : '0') . ($value_6 <= $value_6 ? '1' : '0') . ($value_6 > $value_6 ? '1' : '0') . ($value_6 >= $value_6 ? '1' : '0'), ' ';
if ($value_6 < $value_6 || $value_6 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_6 && $value_6 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_6; $other_value = !($value_6 === $value_6); echo $compared_value + $other_value, "\n";
echo '6 7 ', ($value_6 == $value_7 ? '1' : '0') . ($value_6 != $value_7 ? '1' : '0') . ($value_6 === $value_7 ? '1' : '0') . ($value_6 !== $value_7 ? '1' : '0') . ($value_6 < $value_7 ? '1' : '0') . ($value_6 <= $value_7 ? '1' : '0') . ($value_6 > $value_7 ? '1' : '0') . ($value_6 >= $value_7 ? '1' : '0'), ' ';
if ($value_6 < $value_7 || $value_6 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_7 && $value_6 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_7; $other_value = !($value_6 === $value_7); echo $compared_value + $other_value, "\n";
echo '6 8 ', ($value_6 == $value_8 ? '1' : '0') . ($value_6 != $value_8 ? '1' : '0') . ($value_6 === $value_8 ? '1' : '0') . ($value_6 !== $value_8 ? '1' : '0') . ($value_6 < $value_8 ? '1' : '0') . ($value_6 <= $value_8 ? '1' : '0') . ($value_6 > $value_8 ? '1' : '0') . ($value_6 >= $value_8 ? '1' : '0'), ' ';
if ($value_6 < $value_8 || $value_6 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_8 && $value_6 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_8; $other_value = !($value_6 === $value_8); echo $compared_value + $other_value, "\n";
echo '6 9 ', ($value_6 == $value_9 ? '1' : '0') . ($value_6 != $value_9 ? '1' : '0') . ($value_6 === $value_9 ? '1' : '0') . ($value_6 !== $value_9 ? '1' : '0') . ($value_6 < $value_9 ? '1' : '0') . ($value_6 <= $value_9 ? '1' : '0') . ($value_6 > $value_9 ? '1' : '0') . ($value_6 >= $value_9 ? '1' : '0'), ' ';
if ($value_6 < $value_9 || $value_6 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_9 && $value_6 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_9; $other_value = !($value_6 === $value_9); echo $compared_value + $other_value, "\n";
echo '6 10 ', ($value_6 == $value_10 ? '1' : '0') . ($value_6 != $value_10 ? '1' : '0') . ($value_6 === $value_10 ? '1' : '0') . ($value_6 !== $value_10 ? '1' : '0') . ($value_6 < $value_10 ? '1' : '0') . ($value_6 <= $value_10 ? '1' : '0') . ($value_6 > $value_10 ? '1' : '0') . ($value_6 >= $value_10 ? '1' : '0'), ' ';
if ($value_6 < $value_10 || $value_6 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_10 && $value_6 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_10; $other_value = !($value_6 === $value_10); echo $compared_value + $other_value, "\n";
echo '6 11 ', ($value_6 == $value_11 ? '1' : '0') . ($value_6 != $value_11 ? '1' : '0') . ($value_6 === $value_11 ? '1' : '0') . ($value_6 !== $value_11 ? '1' : '0') . ($value_6 < $value_11 ? '1' : '0') . ($value_6 <= $value_11 ? '1' : '0') . ($value_6 > $value_11 ? '1' : '0') . ($value_6 >= $value_11 ? '1' : '0'), ' ';
if ($value_6 < $value_11 || $value_6 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_11 && $value_6 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_11; $other_value = !($value_6 === $value_11); echo $compared_value + $other_value, "\n";
echo '6 12 ', ($value_6 == $value_12 ? '1' : '0') . ($value_6 != $value_12 ? '1' : '0') . ($value_6 === $value_12 ? '1' : '0') . ($value_6 !== $value_12 ? '1' : '0') . ($value_6 < $value_12 ? '1' : '0') . ($value_6 <= $value_12 ? '1' : '0') . ($value_6 > $value_12 ? '1' : '0') . ($value_6 >= $value_12 ? '1' : '0'), ' ';
if ($value_6 < $value_12 || $value_6 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_12 && $value_6 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_12; $other_value = !($value_6 === $value_12); echo $compared_value + $other_value, "\n";
echo '6 13 ', ($value_6 == $value_13 ? '1' : '0') . ($value_6 != $value_13 ? '1' : '0') . ($value_6 === $value_13 ? '1' : '0') . ($value_6 !== $value_13 ? '1' : '0') . ($value_6 < $value_13 ? '1' : '0') . ($value_6 <= $value_13 ? '1' : '0') . ($value_6 > $value_13 ? '1' : '0') . ($value_6 >= $value_13 ? '1' : '0'), ' ';
if ($value_6 < $value_13 || $value_6 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_13 && $value_6 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_13; $other_value = !($value_6 === $value_13); echo $compared_value + $other_value, "\n";
echo '6 14 ', ($value_6 == $value_14 ? '1' : '0') . ($value_6 != $value_14 ? '1' : '0') . ($value_6 === $value_14 ? '1' : '0') . ($value_6 !== $value_14 ? '1' : '0') . ($value_6 < $value_14 ? '1' : '0') . ($value_6 <= $value_14 ? '1' : '0') . ($value_6 > $value_14 ? '1' : '0') . ($value_6 >= $value_14 ? '1' : '0'), ' ';
if ($value_6 < $value_14 || $value_6 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_14 && $value_6 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_14; $other_value = !($value_6 === $value_14); echo $compared_value + $other_value, "\n";
echo '6 15 ', ($value_6 == $value_15 ? '1' : '0') . ($value_6 != $value_15 ? '1' : '0') . ($value_6 === $value_15 ? '1' : '0') . ($value_6 !== $value_15 ? '1' : '0') . ($value_6 < $value_15 ? '1' : '0') . ($value_6 <= $value_15 ? '1' : '0') . ($value_6 > $value_15 ? '1' : '0') . ($value_6 >= $value_15 ? '1' : '0'), ' ';
if ($value_6 < $value_15 || $value_6 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_15 && $value_6 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_15; $other_value = !($value_6 === $value_15); echo $compared_value + $other_value, "\n";
echo '6 16 ', ($value_6 == $value_16 ? '1' : '0') . ($value_6 != $value_16 ? '1' : '0') . ($value_6 === $value_16 ? '1' : '0') . ($value_6 !== $value_16 ? '1' : '0') . ($value_6 < $value_16 ? '1' : '0') . ($value_6 <= $value_16 ? '1' : '0') . ($value_6 > $value_16 ? '1' : '0') . ($value_6 >= $value_16 ? '1' : '0'), ' ';
if ($value_6 < $value_16 || $value_6 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_16 && $value_6 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_16; $other_value = !($value_6 === $value_16); echo $compared_value + $other_value, "\n";
echo '6 17 ', ($value_6 == $value_17 ? '1' : '0') . ($value_6 != $value_17 ? '1' : '0') . ($value_6 === $value_17 ? '1' : '0') . ($value_6 !== $value_17 ? '1' : '0') . ($value_6 < $value_17 ? '1' : '0') . ($value_6 <= $value_17 ? '1' : '0') . ($value_6 > $value_17 ? '1' : '0') . ($value_6 >= $value_17 ? '1' : '0'), ' ';
if ($value_6 < $value_17 || $value_6 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_17 && $value_6 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_17; $other_value = !($value_6 === $value_17); echo $compared_value + $other_value, "\n";
echo '6 18 ', ($value_6 == $value_18 ? '1' : '0') . ($value_6 != $value_18 ? '1' : '0') . ($value_6 === $value_18 ? '1' : '0') . ($value_6 !== $value_18 ? '1' : '0') . ($value_6 < $value_18 ? '1' : '0') . ($value_6 <= $value_18 ? '1' : '0') . ($value_6 > $value_18 ? '1' : '0') . ($value_6 >= $value_18 ? '1' : '0'), ' ';
if ($value_6 < $value_18 || $value_6 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_18 && $value_6 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_18; $other_value = !($value_6 === $value_18); echo $compared_value + $other_value, "\n";
echo '6 19 ', ($value_6 == $value_19 ? '1' : '0') . ($value_6 != $value_19 ? '1' : '0') . ($value_6 === $value_19 ? '1' : '0') . ($value_6 !== $value_19 ? '1' : '0') . ($value_6 < $value_19 ? '1' : '0') . ($value_6 <= $value_19 ? '1' : '0') . ($value_6 > $value_19 ? '1' : '0') . ($value_6 >= $value_19 ? '1' : '0'), ' ';
if ($value_6 < $value_19 || $value_6 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_19 && $value_6 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_19; $other_value = !($value_6 === $value_19); echo $compared_value + $other_value, "\n";
echo '6 20 ', ($value_6 == $value_20 ? '1' : '0') . ($value_6 != $value_20 ? '1' : '0') . ($value_6 === $value_20 ? '1' : '0') . ($value_6 !== $value_20 ? '1' : '0') . ($value_6 < $value_20 ? '1' : '0') . ($value_6 <= $value_20 ? '1' : '0') . ($value_6 > $value_20 ? '1' : '0') . ($value_6 >= $value_20 ? '1' : '0'), ' ';
if ($value_6 < $value_20 || $value_6 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_20 && $value_6 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_20; $other_value = !($value_6 === $value_20); echo $compared_value + $other_value, "\n";
echo '6 21 ', ($value_6 == $value_21 ? '1' : '0') . ($value_6 != $value_21 ? '1' : '0') . ($value_6 === $value_21 ? '1' : '0') . ($value_6 !== $value_21 ? '1' : '0') . ($value_6 < $value_21 ? '1' : '0') . ($value_6 <= $value_21 ? '1' : '0') . ($value_6 > $value_21 ? '1' : '0') . ($value_6 >= $value_21 ? '1' : '0'), ' ';
if ($value_6 < $value_21 || $value_6 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_21 && $value_6 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_21; $other_value = !($value_6 === $value_21); echo $compared_value + $other_value, "\n";
echo '6 22 ', ($value_6 == $value_22 ? '1' : '0') . ($value_6 != $value_22 ? '1' : '0') . ($value_6 === $value_22 ? '1' : '0') . ($value_6 !== $value_22 ? '1' : '0') . ($value_6 < $value_22 ? '1' : '0') . ($value_6 <= $value_22 ? '1' : '0') . ($value_6 > $value_22 ? '1' : '0') . ($value_6 >= $value_22 ? '1' : '0'), ' ';
if ($value_6 < $value_22 || $value_6 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_6 >= $value_22 && $value_6 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_6 <= $value_22; $other_value = !($value_6 === $value_22); echo $compared_value + $other_value, "\n";
echo '7 0 ', ($value_7 == $value_0 ? '1' : '0') . ($value_7 != $value_0 ? '1' : '0') . ($value_7 === $value_0 ? '1' : '0') . ($value_7 !== $value_0 ? '1' : '0') . ($value_7 < $value_0 ? '1' : '0') . ($value_7 <= $value_0 ? '1' : '0') . ($value_7 > $value_0 ? '1' : '0') . ($value_7 >= $value_0 ? '1' : '0'), ' ';
if ($value_7 < $value_0 || $value_7 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_0 && $value_7 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_0; $other_value = !($value_7 === $value_0); echo $compared_value + $other_value, "\n";
echo '7 1 ', ($value_7 == $value_1 ? '1' : '0') . ($value_7 != $value_1 ? '1' : '0') . ($value_7 === $value_1 ? '1' : '0') . ($value_7 !== $value_1 ? '1' : '0') . ($value_7 < $value_1 ? '1' : '0') . ($value_7 <= $value_1 ? '1' : '0') . ($value_7 > $value_1 ? '1' : '0') . ($value_7 >= $value_1 ? '1' : '0'), ' ';
if ($value_7 < $value_1 || $value_7 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_1 && $value_7 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_1; $other_value = !($value_7 === $value_1); echo $compared_value + $other_value, "\n";
echo '7 2 ', ($value_7 == $value_2 ? '1' : '0') . ($value_7 != $value_2 ? '1' : '0') . ($value_7 === $value_2 ? '1' : '0') . ($value_7 !== $value_2 ? '1' : '0') . ($value_7 < $value_2 ? '1' : '0') . ($value_7 <= $value_2 ? '1' : '0') . ($value_7 > $value_2 ? '1' : '0') . ($value_7 >= $value_2 ? '1' : '0'), ' ';
if ($value_7 < $value_2 || $value_7 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_2 && $value_7 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_2; $other_value = !($value_7 === $value_2); echo $compared_value + $other_value, "\n";
echo '7 3 ', ($value_7 == $value_3 ? '1' : '0') . ($value_7 != $value_3 ? '1' : '0') . ($value_7 === $value_3 ? '1' : '0') . ($value_7 !== $value_3 ? '1' : '0') . ($value_7 < $value_3 ? '1' : '0') . ($value_7 <= $value_3 ? '1' : '0') . ($value_7 > $value_3 ? '1' : '0') . ($value_7 >= $value_3 ? '1' : '0'), ' ';
if ($value_7 < $value_3 || $value_7 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_3 && $value_7 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_3; $other_value = !($value_7 === $value_3); echo $compared_value + $other_value, "\n";
echo '7 4 ', ($value_7 == $value_4 ? '1' : '0') . ($value_7 != $value_4 ? '1' : '0') . ($value_7 === $value_4 ? '1' : '0') . ($value_7 !== $value_4 ? '1' : '0') . ($value_7 < $value_4 ? '1' : '0') . ($value_7 <= $value_4 ? '1' : '0') . ($value_7 > $value_4 ? '1' : '0') . ($value_7 >= $value_4 ? '1' : '0'), ' ';
if ($value_7 < $value_4 || $value_7 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_4 && $value_7 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_4; $other_value = !($value_7 === $value_4); echo $compared_value + $other_value, "\n";
echo '7 5 ', ($value_7 == $value_5 ? '1' : '0') . ($value_7 != $value_5 ? '1' : '0') . ($value_7 === $value_5 ? '1' : '0') . ($value_7 !== $value_5 ? '1' : '0') . ($value_7 < $value_5 ? '1' : '0') . ($value_7 <= $value_5 ? '1' : '0') . ($value_7 > $value_5 ? '1' : '0') . ($value_7 >= $value_5 ? '1' : '0'), ' ';
if ($value_7 < $value_5 || $value_7 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_5 && $value_7 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_5; $other_value = !($value_7 === $value_5); echo $compared_value + $other_value, "\n";
echo '7 6 ', ($value_7 == $value_6 ? '1' : '0') . ($value_7 != $value_6 ? '1' : '0') . ($value_7 === $value_6 ? '1' : '0') . ($value_7 !== $value_6 ? '1' : '0') . ($value_7 < $value_6 ? '1' : '0') . ($value_7 <= $value_6 ? '1' : '0') . ($value_7 > $value_6 ? '1' : '0') . ($value_7 >= $value_6 ? '1' : '0'), ' ';
if ($value_7 < $value_6 || $value_7 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_6 && $value_7 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_6; $other_value = !($value_7 === $value_6); echo $compared_value + $other_value, "\n";
echo '7 7 ', ($value_7 == $value_7 ? '1' : '0') . ($value_7 != $value_7 ? '1' : '0') . ($value_7 === $value_7 ? '1' : '0') . ($value_7 !== $value_7 ? '1' : '0') . ($value_7 < $value_7 ? '1' : '0') . ($value_7 <= $value_7 ? '1' : '0') . ($value_7 > $value_7 ? '1' : '0') . ($value_7 >= $value_7 ? '1' : '0'), ' ';
if ($value_7 < $value_7 || $value_7 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_7 && $value_7 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_7; $other_value = !($value_7 === $value_7); echo $compared_value + $other_value, "\n";
echo '7 8 ', ($value_7 == $value_8 ? '1' : '0') . ($value_7 != $value_8 ? '1' : '0') . ($value_7 === $value_8 ? '1' : '0') . ($value_7 !== $value_8 ? '1' : '0') . ($value_7 < $value_8 ? '1' : '0') . ($value_7 <= $value_8 ? '1' : '0') . ($value_7 > $value_8 ? '1' : '0') . ($value_7 >= $value_8 ? '1' : '0'), ' ';
if ($value_7 < $value_8 || $value_7 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_8 && $value_7 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_8; $other_value = !($value_7 === $value_8); echo $compared_value + $other_value, "\n";
echo '7 9 ', ($value_7 == $value_9 ? '1' : '0') . ($value_7 != $value_9 ? '1' : '0') . ($value_7 === $value_9 ? '1' : '0') . ($value_7 !== $value_9 ? '1' : '0') . ($value_7 < $value_9 ? '1' : '0') . ($value_7 <= $value_9 ? '1' : '0') . ($value_7 > $value_9 ? '1' : '0') . ($value_7 >= $value_9 ? '1' : '0'), ' ';
if ($value_7 < $value_9 || $value_7 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_9 && $value_7 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_9; $other_value = !($value_7 === $value_9); echo $compared_value + $other_value, "\n";
echo '7 10 ', ($value_7 == $value_10 ? '1' : '0') . ($value_7 != $value_10 ? '1' : '0') . ($value_7 === $value_10 ? '1' : '0') . ($value_7 !== $value_10 ? '1' : '0') . ($value_7 < $value_10 ? '1' : '0') . ($value_7 <= $value_10 ? '1' : '0') . ($value_7 > $value_10 ? '1' : '0') . ($value_7 >= $value_10 ? '1' : '0'), ' ';
if ($value_7 < $value_10 || $value_7 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_10 && $value_7 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_10; $other_value = !($value_7 === $value_10); echo $compared_value + $other_value, "\n";
echo '7 11 ', ($value_7 == $value_11 ? '1' : '0') . ($value_7 != $value_11 ? '1' : '0') . ($value_7 === $value_11 ? '1' : '0') . ($value_7 !== $value_11 ? '1' : '0') . ($value_7 < $value_11 ? '1' : '0') . ($value_7 <= $value_11 ? '1' : '0') . ($value_7 > $value_11 ? '1' : '0') . ($value_7 >= $value_11 ? '1' : '0'), ' ';
if ($value_7 < $value_11 || $value_7 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_11 && $value_7 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_11; $other_value = !($value_7 === $value_11); echo $compared_value + $other_value, "\n";
echo '7 12 ', ($value_7 == $value_12 ? '1' : '0') . ($value_7 != $value_12 ? '1' : '0') . ($value_7 === $value_12 ? '1' : '0') . ($value_7 !== $value_12 ? '1' : '0') . ($value_7 < $value_12 ? '1' : '0') . ($value_7 <= $value_12 ? '1' : '0') . ($value_7 > $value_12 ? '1' : '0') . ($value_7 >= $value_12 ? '1' : '0'), ' ';
if ($value_7 < $value_12 || $value_7 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_12 && $value_7 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_12; $other_value = !($value_7 === $value_12); echo $compared_value + $other_value, "\n";
echo '7 13 ', ($value_7 == $value_13 ? '1' : '0') . ($value_7 != $value_13 ? '1' : '0') . ($value_7 === $value_13 ? '1' : '0') . ($value_7 !== $value_13 ? '1' : '0') . ($value_7 < $value_13 ? '1' : '0') . ($value_7 <= $value_13 ? '1' : '0') . ($value_7 > $value_13 ? '1' : '0') . ($value_7 >= $value_13 ? '1' : '0'), ' ';
if ($value_7 < $value_13 || $value_7 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_13 && $value_7 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_13; $other_value = !($value_7 === $value_13); echo $compared_value + $other_value, "\n";
echo '7 14 ', ($value_7 == $value_14 ? '1' : '0') . ($value_7 != $value_14 ? '1' : '0') . ($value_7 === $value_14 ? '1' : '0') . ($value_7 !== $value_14 ? '1' : '0') . ($value_7 < $value_14 ? '1' : '0') . ($value_7 <= $value_14 ? '1' : '0') . ($value_7 > $value_14 ? '1' : '0') . ($value_7 >= $value_14 ? '1' : '0'), ' ';
if ($value_7 < $value_14 || $value_7 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_14 && $value_7 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_14; $other_value = !($value_7 === $value_14); echo $compared_value + $other_value, "\n";
echo '7 15 ', ($value_7 == $value_15 ? '1' : '0') . ($value_7 != $value_15 ? '1' : '0') . ($value_7 === $value_15 ? '1' : '0') . ($value_7 !== $value_15 ? '1' : '0') . ($value_7 < $value_15 ? '1' : '0') . ($value_7 <= $value_15 ? '1' : '0') . ($value_7 > $value_15 ? '1' : '0') . ($value_7 >= $value_15 ? '1' : '0'), ' ';
if ($value_7 < $value_15 || $value_7 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_15 && $value_7 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_15; $other_value = !($value_7 === $value_15); echo $compared_value + $other_value, "\n";
echo '7 16 ', ($value_7 == $value_16 ? '1' : '0') . ($value_7 != $value_16 ? '1' : '0') . ($value_7 === $value_16 ? '1' : '0') . ($value_7 !== $value_16 ? '1' : '0') . ($value_7 < $value_16 ? '1' : '0') . ($value_7 <= $value_16 ? '1' : '0') . ($value_7 > $value_16 ? '1' : '0') . ($value_7 >= $value_16 ? '1' : '0'), ' ';
if ($value_7 < $value_16 || $value_7 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_16 && $value_7 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_16; $other_value = !($value_7 === $value_16); echo $compared_value + $other_value, "\n";
echo '7 17 ', ($value_7 == $value_17 ? '1' : '0') . ($value_7 != $value_17 ? '1' : '0') . ($value_7 === $value_17 ? '1' : '0') . ($value_7 !== $value_17 ? '1' : '0') . ($value_7 < $value_17 ? '1' : '0') . ($value_7 <= $value_17 ? '1' : '0') . ($value_7 > $value_17 ? '1' : '0') . ($value_7 >= $value_17 ? '1' : '0'), ' ';
if ($value_7 < $value_17 || $value_7 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_17 && $value_7 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_17; $other_value = !($value_7 === $value_17); echo $compared_value + $other_value, "\n";
echo '7 18 ', ($value_7 == $value_18 ? '1' : '0') . ($value_7 != $value_18 ? '1' : '0') . ($value_7 === $value_18 ? '1' : '0') . ($value_7 !== $value_18 ? '1' : '0') . ($value_7 < $value_18 ? '1' : '0') . ($value_7 <= $value_18 ? '1' : '0') . ($value_7 > $value_18 ? '1' : '0') . ($value_7 >= $value_18 ? '1' : '0'), ' ';
if ($value_7 < $value_18 || $value_7 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_18 && $value_7 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_18; $other_value = !($value_7 === $value_18); echo $compared_value + $other_value, "\n";
echo '7 19 ', ($value_7 == $value_19 ? '1' : '0') . ($value_7 != $value_19 ? '1' : '0') . ($value_7 === $value_19 ? '1' : '0') . ($value_7 !== $value_19 ? '1' : '0') . ($value_7 < $value_19 ? '1' : '0') . ($value_7 <= $value_19 ? '1' : '0') . ($value_7 > $value_19 ? '1' : '0') . ($value_7 >= $value_19 ? '1' : '0'), ' ';
if ($value_7 < $value_19 || $value_7 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_19 && $value_7 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_19; $other_value = !($value_7 === $value_19); echo $compared_value + $other_value, "\n";
echo '7 20 ', ($value_7 == $value_20 ? '1' : '0') . ($value_7 != $value_20 ? '1' : '0') . ($value_7 === $value_20 ? '1' : '0') . ($value_7 !== $value_20 ? '1' : '0') . ($value_7 < $value_20 ? '1' : '0') . ($value_7 <= $value_20 ? '1' : '0') . ($value_7 > $value_20 ? '1' : '0') . ($value_7 >= $value_20 ? '1' : '0'), ' ';
if ($value_7 < $value_20 || $value_7 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_20 && $value_7 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_20; $other_value = !($value_7 === $value_20); echo $compared_value + $other_value, "\n";
echo '7 21 ', ($value_7 == $value_21 ? '1' : '0') . ($value_7 != $value_21 ? '1' : '0') . ($value_7 === $value_21 ? '1' : '0') . ($value_7 !== $value_21 ? '1' : '0') . ($value_7 < $value_21 ? '1' : '0') . ($value_7 <= $value_21 ? '1' : '0') . ($value_7 > $value_21 ? '1' : '0') . ($value_7 >= $value_21 ? '1' : '0'), ' ';
if ($value_7 < $value_21 || $value_7 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_21 && $value_7 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_21; $other_value = !($value_7 === $value_21); echo $compared_value + $other_value, "\n";
echo '7 22 ', ($value_7 == $value_22 ? '1' : '0') . ($value_7 != $value_22 ? '1' : '0') . ($value_7 === $value_22 ? '1' : '0') . ($value_7 !== $value_22 ? '1' : '0') . ($value_7 < $value_22 ? '1' : '0') . ($value_7 <= $value_22 ? '1' : '0') . ($value_7 > $value_22 ? '1' : '0') . ($value_7 >= $value_22 ? '1' : '0'), ' ';
if ($value_7 < $value_22 || $value_7 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_7 >= $value_22 && $value_7 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_7 <= $value_22; $other_value = !($value_7 === $value_22); echo $compared_value + $other_value, "\n";
echo '8 0 ', ($value_8 == $value_0 ? '1' : '0') . ($value_8 != $value_0 ? '1' : '0') . ($value_8 === $value_0 ? '1' : '0') . ($value_8 !== $value_0 ? '1' : '0') . ($value_8 < $value_0 ? '1' : '0') . ($value_8 <= $value_0 ? '1' : '0') . ($value_8 > $value_0 ? '1' : '0') . ($value_8 >= $value_0 ? '1' : '0'), ' ';
if ($value_8 < $value_0 || $value_8 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_0 && $value_8 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_0; $other_value = !($value_8 === $value_0); echo $compared_value + $other_value, "\n";
echo '8 1 ', ($value_8 == $value_1 ? '1' : '0') . ($value_8 != $value_1 ? '1' : '0') . ($value_8 === $value_1 ? '1' : '0') . ($value_8 !== $value_1 ? '1' : '0') . ($value_8 < $value_1 ? '1' : '0') . ($value_8 <= $value_1 ? '1' : '0') . ($value_8 > $value_1 ? '1' : '0') . ($value_8 >= $value_1 ? '1' : '0'), ' ';
if ($value_8 < $value_1 || $value_8 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_1 && $value_8 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_1; $other_value = !($value_8 === $value_1); echo $compared_value + $other_value, "\n";
echo '8 2 ', ($value_8 == $value_2 ? '1' : '0') . ($value_8 != $value_2 ? '1' : '0') . ($value_8 === $value_2 ? '1' : '0') . ($value_8 !== $value_2 ? '1' : '0') . ($value_8 < $value_2 ? '1' : '0') . ($value_8 <= $value_2 ? '1' : '0') . ($value_8 > $value_2 ? '1' : '0') . ($value_8 >= $value_2 ? '1' : '0'), ' ';
if ($value_8 < $value_2 || $value_8 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_2 && $value_8 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_2; $other_value = !($value_8 === $value_2); echo $compared_value + $other_value, "\n";
echo '8 3 ', ($value_8 == $value_3 ? '1' : '0') . ($value_8 != $value_3 ? '1' : '0') . ($value_8 === $value_3 ? '1' : '0') . ($value_8 !== $value_3 ? '1' : '0') . ($value_8 < $value_3 ? '1' : '0') . ($value_8 <= $value_3 ? '1' : '0') . ($value_8 > $value_3 ? '1' : '0') . ($value_8 >= $value_3 ? '1' : '0'), ' ';
if ($value_8 < $value_3 || $value_8 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_3 && $value_8 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_3; $other_value = !($value_8 === $value_3); echo $compared_value + $other_value, "\n";
echo '8 4 ', ($value_8 == $value_4 ? '1' : '0') . ($value_8 != $value_4 ? '1' : '0') . ($value_8 === $value_4 ? '1' : '0') . ($value_8 !== $value_4 ? '1' : '0') . ($value_8 < $value_4 ? '1' : '0') . ($value_8 <= $value_4 ? '1' : '0') . ($value_8 > $value_4 ? '1' : '0') . ($value_8 >= $value_4 ? '1' : '0'), ' ';
if ($value_8 < $value_4 || $value_8 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_4 && $value_8 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_4; $other_value = !($value_8 === $value_4); echo $compared_value + $other_value, "\n";
echo '8 5 ', ($value_8 == $value_5 ? '1' : '0') . ($value_8 != $value_5 ? '1' : '0') . ($value_8 === $value_5 ? '1' : '0') . ($value_8 !== $value_5 ? '1' : '0') . ($value_8 < $value_5 ? '1' : '0') . ($value_8 <= $value_5 ? '1' : '0') . ($value_8 > $value_5 ? '1' : '0') . ($value_8 >= $value_5 ? '1' : '0'), ' ';
if ($value_8 < $value_5 || $value_8 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_5 && $value_8 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_5; $other_value = !($value_8 === $value_5); echo $compared_value + $other_value, "\n";
echo '8 6 ', ($value_8 == $value_6 ? '1' : '0') . ($value_8 != $value_6 ? '1' : '0') . ($value_8 === $value_6 ? '1' : '0') . ($value_8 !== $value_6 ? '1' : '0') . ($value_8 < $value_6 ? '1' : '0') . ($value_8 <= $value_6 ? '1' : '0') . ($value_8 > $value_6 ? '1' : '0') . ($value_8 >= $value_6 ? '1' : '0'), ' ';
if ($value_8 < $value_6 || $value_8 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_6 && $value_8 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_6; $other_value = !($value_8 === $value_6); echo $compared_value + $other_value, "\n";
echo '8 7 ', ($value_8 == $value_7 ? '1' : '0') . ($value_8 != $value_7 ? '1' : '0') . ($value_8 === $value_7 ? '1' : '0') . ($value_8 !== $value_7 ? '1' : '0') . ($value_8 < $value_7 ? '1' : '0') . ($value_8 <= $value_7 ? '1' : '0') . ($value_8 > $value_7 ? '1' : '0') . ($value_8 >= $value_7 ? '1' : '0'), ' ';
if ($value_8 < $value_7 || $value_8 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_7 && $value_8 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_7; $other_value = !($value_8 === $value_7); echo $compared_value + $other_value, "\n";
echo '8 8 ', ($value_8 == $value_8 ? '1' : '0') . ($value_8 != $value_8 ? '1' : '0') . ($value_8 === $value_8 ? '1' : '0') . ($value_8 !== $value_8 ? '1' : '0') . ($value_8 < $value_8 ? '1' : '0') . ($value_8 <= $value_8 ? '1' : '0') . ($value_8 > $value_8 ? '1' : '0') . ($value_8 >= $value_8 ? '1' : '0'), ' ';
if ($value_8 < $value_8 || $value_8 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_8 && $value_8 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_8; $other_value = !($value_8 === $value_8); echo $compared_value + $other_value, "\n";
echo '8 9 ', ($value_8 == $value_9 ? '1' : '0') . ($value_8 != $value_9 ? '1' : '0') . ($value_8 === $value_9 ? '1' : '0') . ($value_8 !== $value_9 ? '1' : '0') . ($value_8 < $value_9 ? '1' : '0') . ($value_8 <= $value_9 ? '1' : '0') . ($value_8 > $value_9 ? '1' : '0') . ($value_8 >= $value_9 ? '1' : '0'), ' ';
if ($value_8 < $value_9 || $value_8 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_9 && $value_8 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_9; $other_value = !($value_8 === $value_9); echo $compared_value + $other_value, "\n";
echo '8 10 ', ($value_8 == $value_10 ? '1' : '0') . ($value_8 != $value_10 ? '1' : '0') . ($value_8 === $value_10 ? '1' : '0') . ($value_8 !== $value_10 ? '1' : '0') . ($value_8 < $value_10 ? '1' : '0') . ($value_8 <= $value_10 ? '1' : '0') . ($value_8 > $value_10 ? '1' : '0') . ($value_8 >= $value_10 ? '1' : '0'), ' ';
if ($value_8 < $value_10 || $value_8 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_10 && $value_8 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_10; $other_value = !($value_8 === $value_10); echo $compared_value + $other_value, "\n";
echo '8 11 ', ($value_8 == $value_11 ? '1' : '0') . ($value_8 != $value_11 ? '1' : '0') . ($value_8 === $value_11 ? '1' : '0') . ($value_8 !== $value_11 ? '1' : '0') . ($value_8 < $value_11 ? '1' : '0') . ($value_8 <= $value_11 ? '1' : '0') . ($value_8 > $value_11 ? '1' : '0') . ($value_8 >= $value_11 ? '1' : '0'), ' ';
if ($value_8 < $value_11 || $value_8 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_11 && $value_8 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_11; $other_value = !($value_8 === $value_11); echo $compared_value + $other_value, "\n";
echo '8 12 ', ($value_8 == $value_12 ? '1' : '0') . ($value_8 != $value_12 ? '1' : '0') . ($value_8 === $value_12 ? '1' : '0') . ($value_8 !== $value_12 ? '1' : '0') . ($value_8 < $value_12 ? '1' : '0') . ($value_8 <= $value_12 ? '1' : '0') . ($value_8 > $value_12 ? '1' : '0') . ($value_8 >= $value_12 ? '1' : '0'), ' ';
if ($value_8 < $value_12 || $value_8 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_12 && $value_8 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_12; $other_value = !($value_8 === $value_12); echo $compared_value + $other_value, "\n";
echo '8 13 ', ($value_8 == $value_13 ? '1' : '0') . ($value_8 != $value_13 ? '1' : '0') . ($value_8 === $value_13 ? '1' : '0') . ($value_8 !== $value_13 ? '1' : '0') . ($value_8 < $value_13 ? '1' : '0') . ($value_8 <= $value_13 ? '1' : '0') . ($value_8 > $value_13 ? '1' : '0') . ($value_8 >= $value_13 ? '1' : '0'), ' ';
if ($value_8 < $value_13 || $value_8 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_13 && $value_8 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_13; $other_value = !($value_8 === $value_13); echo $compared_value + $other_value, "\n";
echo '8 14 ', ($value_8 == $value_14 ? '1' : '0') . ($value_8 != $value_14 ? '1' : '0') . ($value_8 === $value_14 ? '1' : '0') . ($value_8 !== $value_14 ? '1' : '0') . ($value_8 < $value_14 ? '1' : '0') . ($value_8 <= $value_14 ? '1' : '0') . ($value_8 > $value_14 ? '1' : '0') . ($value_8 >= $value_14 ? '1' : '0'), ' ';
if ($value_8 < $value_14 || $value_8 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_14 && $value_8 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_14; $other_value = !($value_8 === $value_14); echo $compared_value + $other_value, "\n";
echo '8 15 ', ($value_8 == $value_15 ? '1' : '0') . ($value_8 != $value_15 ? '1' : '0') . ($value_8 === $value_15 ? '1' : '0') . ($value_8 !== $value_15 ? '1' : '0') . ($value_8 < $value_15 ? '1' : '0') . ($value_8 <= $value_15 ? '1' : '0') . ($value_8 > $value_15 ? '1' : '0') . ($value_8 >= $value_15 ? '1' : '0'), ' ';
if ($value_8 < $value_15 || $value_8 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_15 && $value_8 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_15; $other_value = !($value_8 === $value_15); echo $compared_value + $other_value, "\n";
echo '8 16 ', ($value_8 == $value_16 ? '1' : '0') . ($value_8 != $value_16 ? '1' : '0') . ($value_8 === $value_16 ? '1' : '0') . ($value_8 !== $value_16 ? '1' : '0') . ($value_8 < $value_16 ? '1' : '0') . ($value_8 <= $value_16 ? '1' : '0') . ($value_8 > $value_16 ? '1' : '0') . ($value_8 >= $value_16 ? '1' : '0'), ' ';
if ($value_8 < $value_16 || $value_8 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_16 && $value_8 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_16; $other_value = !($value_8 === $value_16); echo $compared_value + $other_value, "\n";
echo '8 17 ', ($value_8 == $value_17 ? '1' : '0') . ($value_8 != $value_17 ? '1' : '0') . ($value_8 === $value_17 ? '1' : '0') . ($value_8 !== $value_17 ? '1' : '0') . ($value_8 < $value_17 ? '1' : '0') . ($value_8 <= $value_17 ? '1' : '0') . ($value_8 > $value_17 ? '1' : '0') . ($value_8 >= $value_17 ? '1' : '0'), ' ';
if ($value_8 < $value_17 || $value_8 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_17 && $value_8 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_17; $other_value = !($value_8 === $value_17); echo $compared_value + $other_value, "\n";
echo '8 18 ', ($value_8 == $value_18 ? '1' : '0') . ($value_8 != $value_18 ? '1' : '0') . ($value_8 === $value_18 ? '1' : '0') . ($value_8 !== $value_18 ? '1' : '0') . ($value_8 < $value_18 ? '1' : '0') . ($value_8 <= $value_18 ? '1' : '0') . ($value_8 > $value_18 ? '1' : '0') . ($value_8 >= $value_18 ? '1' : '0'), ' ';
if ($value_8 < $value_18 || $value_8 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_18 && $value_8 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_18; $other_value = !($value_8 === $value_18); echo $compared_value + $other_value, "\n";
echo '8 19 ', ($value_8 == $value_19 ? '1' : '0') . ($value_8 != $value_19 ? '1' : '0') . ($value_8 === $value_19 ? '1' : '0') . ($value_8 !== $value_19 ? '1' : '0') . ($value_8 < $value_19 ? '1' : '0') . ($value_8 <= $value_19 ? '1' : '0') . ($value_8 > $value_19 ? '1' : '0') . ($value_8 >= $value_19 ? '1' : '0'), ' ';
if ($value_8 < $value_19 || $value_8 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_19 && $value_8 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_19; $other_value = !($value_8 === $value_19); echo $compared_value + $other_value, "\n";
echo '8 20 ', ($value_8 == $value_20 ? '1' : '0') . ($value_8 != $value_20 ? '1' : '0') . ($value_8 === $value_20 ? '1' : '0') . ($value_8 !== $value_20 ? '1' : '0') . ($value_8 < $value_20 ? '1' : '0') . ($value_8 <= $value_20 ? '1' : '0') . ($value_8 > $value_20 ? '1' : '0') . ($value_8 >= $value_20 ? '1' : '0'), ' ';
if ($value_8 < $value_20 || $value_8 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_20 && $value_8 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_20; $other_value = !($value_8 === $value_20); echo $compared_value + $other_value, "\n";
echo '8 21 ', ($value_8 == $value_21 ? '1' : '0') . ($value_8 != $value_21 ? '1' : '0') . ($value_8 === $value_21 ? '1' : '0') . ($value_8 !== $value_21 ? '1' : '0') . ($value_8 < $value_21 ? '1' : '0') . ($value_8 <= $value_21 ? '1' : '0') . ($value_8 > $value_21 ? '1' : '0') . ($value_8 >= $value_21 ? '1' : '0'), ' ';
if ($value_8 < $value_21 || $value_8 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_21 && $value_8 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_21; $other_value = !($value_8 === $value_21); echo $compared_value + $other_value, "\n";
echo '8 22 ', ($value_8 == $value_22 ? '1' : '0') . ($value_8 != $value_22 ? '1' : '0') . ($value_8 === $value_22 ? '1' : '0') . ($value_8 !== $value_22 ? '1' : '0') . ($value_8 < $value_22 ? '1' : '0') . ($value_8 <= $value_22 ? '1' : '0') . ($value_8 > $value_22 ? '1' : '0') . ($value_8 >= $value_22 ? '1' : '0'), ' ';
if ($value_8 < $value_22 || $value_8 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_8 >= $value_22 && $value_8 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_8 <= $value_22; $other_value = !($value_8 === $value_22); echo $compared_value + $other_value, "\n";
echo '9 0 ', ($value_9 == $value_0 ? '1' : '0') . ($value_9 != $value_0 ? '1' : '0') . ($value_9 === $value_0 ? '1' : '0') . ($value_9 !== $value_0 ? '1' : '0') . ($value_9 < $value_0 ? '1' : '0') . ($value_9 <= $value_0 ? '1' : '0') . ($value_9 > $value_0 ? '1' : '0') . ($value_9 >= $value_0 ? '1' : '0'), ' ';
if ($value_9 < $value_0 || $value_9 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_0 && $value_9 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_0; $other_value = !($value_9 === $value_0); echo $compared_value + $other_value, "\n";
echo '9 1 ', ($value_9 == $value_1 ? '1' : '0') . ($value_9 != $value_1 ? '1' : '0') . ($value_9 === $value_1 ? '1' : '0') . ($value_9 !== $value_1 ? '1' : '0') . ($value_9 < $value_1 ? '1' : '0') . ($value_9 <= $value_1 ? '1' : '0') . ($value_9 > $value_1 ? '1' : '0') . ($value_9 >= $value_1 ? '1' : '0'), ' ';
if ($value_9 < $value_1 || $value_9 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_1 && $value_9 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_1; $other_value = !($value_9 === $value_1); echo $compared_value + $other_value, "\n";
echo '9 2 ', ($value_9 == $value_2 ? '1' : '0') . ($value_9 != $value_2 ? '1' : '0') . ($value_9 === $value_2 ? '1' : '0') . ($value_9 !== $value_2 ? '1' : '0') . ($value_9 < $value_2 ? '1' : '0') . ($value_9 <= $value_2 ? '1' : '0') . ($value_9 > $value_2 ? '1' : '0') . ($value_9 >= $value_2 ? '1' : '0'), ' ';
if ($value_9 < $value_2 || $value_9 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_2 && $value_9 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_2; $other_value = !($value_9 === $value_2); echo $compared_value + $other_value, "\n";
echo '9 3 ', ($value_9 == $value_3 ? '1' : '0') . ($value_9 != $value_3 ? '1' : '0') . ($value_9 === $value_3 ? '1' : '0') . ($value_9 !== $value_3 ? '1' : '0') . ($value_9 < $value_3 ? '1' : '0') . ($value_9 <= $value_3 ? '1' : '0') . ($value_9 > $value_3 ? '1' : '0') . ($value_9 >= $value_3 ? '1' : '0'), ' ';
if ($value_9 < $value_3 || $value_9 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_3 && $value_9 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_3; $other_value = !($value_9 === $value_3); echo $compared_value + $other_value, "\n";
echo '9 4 ', ($value_9 == $value_4 ? '1' : '0') . ($value_9 != $value_4 ? '1' : '0') . ($value_9 === $value_4 ? '1' : '0') . ($value_9 !== $value_4 ? '1' : '0') . ($value_9 < $value_4 ? '1' : '0') . ($value_9 <= $value_4 ? '1' : '0') . ($value_9 > $value_4 ? '1' : '0') . ($value_9 >= $value_4 ? '1' : '0'), ' ';
if ($value_9 < $value_4 || $value_9 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_4 && $value_9 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_4; $other_value = !($value_9 === $value_4); echo $compared_value + $other_value, "\n";
echo '9 5 ', ($value_9 == $value_5 ? '1' : '0') . ($value_9 != $value_5 ? '1' : '0') . ($value_9 === $value_5 ? '1' : '0') . ($value_9 !== $value_5 ? '1' : '0') . ($value_9 < $value_5 ? '1' : '0') . ($value_9 <= $value_5 ? '1' : '0') . ($value_9 > $value_5 ? '1' : '0') . ($value_9 >= $value_5 ? '1' : '0'), ' ';
if ($value_9 < $value_5 || $value_9 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_5 && $value_9 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_5; $other_value = !($value_9 === $value_5); echo $compared_value + $other_value, "\n";
echo '9 6 ', ($value_9 == $value_6 ? '1' : '0') . ($value_9 != $value_6 ? '1' : '0') . ($value_9 === $value_6 ? '1' : '0') . ($value_9 !== $value_6 ? '1' : '0') . ($value_9 < $value_6 ? '1' : '0') . ($value_9 <= $value_6 ? '1' : '0') . ($value_9 > $value_6 ? '1' : '0') . ($value_9 >= $value_6 ? '1' : '0'), ' ';
if ($value_9 < $value_6 || $value_9 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_6 && $value_9 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_6; $other_value = !($value_9 === $value_6); echo $compared_value + $other_value, "\n";
echo '9 7 ', ($value_9 == $value_7 ? '1' : '0') . ($value_9 != $value_7 ? '1' : '0') . ($value_9 === $value_7 ? '1' : '0') . ($value_9 !== $value_7 ? '1' : '0') . ($value_9 < $value_7 ? '1' : '0') . ($value_9 <= $value_7 ? '1' : '0') . ($value_9 > $value_7 ? '1' : '0') . ($value_9 >= $value_7 ? '1' : '0'), ' ';
if ($value_9 < $value_7 || $value_9 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_7 && $value_9 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_7; $other_value = !($value_9 === $value_7); echo $compared_value + $other_value, "\n";
echo '9 8 ', ($value_9 == $value_8 ? '1' : '0') . ($value_9 != $value_8 ? '1' : '0') . ($value_9 === $value_8 ? '1' : '0') . ($value_9 !== $value_8 ? '1' : '0') . ($value_9 < $value_8 ? '1' : '0') . ($value_9 <= $value_8 ? '1' : '0') . ($value_9 > $value_8 ? '1' : '0') . ($value_9 >= $value_8 ? '1' : '0'), ' ';
if ($value_9 < $value_8 || $value_9 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_8 && $value_9 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_8; $other_value = !($value_9 === $value_8); echo $compared_value + $other_value, "\n";
echo '9 9 ', ($value_9 == $value_9 ? '1' : '0') . ($value_9 != $value_9 ? '1' : '0') . ($value_9 === $value_9 ? '1' : '0') . ($value_9 !== $value_9 ? '1' : '0') . ($value_9 < $value_9 ? '1' : '0') . ($value_9 <= $value_9 ? '1' : '0') . ($value_9 > $value_9 ? '1' : '0') . ($value_9 >= $value_9 ? '1' : '0'), ' ';
if ($value_9 < $value_9 || $value_9 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_9 && $value_9 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_9; $other_value = !($value_9 === $value_9); echo $compared_value + $other_value, "\n";
echo '9 10 ', ($value_9 == $value_10 ? '1' : '0') . ($value_9 != $value_10 ? '1' : '0') . ($value_9 === $value_10 ? '1' : '0') . ($value_9 !== $value_10 ? '1' : '0') . ($value_9 < $value_10 ? '1' : '0') . ($value_9 <= $value_10 ? '1' : '0') . ($value_9 > $value_10 ? '1' : '0') . ($value_9 >= $value_10 ? '1' : '0'), ' ';
if ($value_9 < $value_10 || $value_9 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_10 && $value_9 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_10; $other_value = !($value_9 === $value_10); echo $compared_value + $other_value, "\n";
echo '9 11 ', ($value_9 == $value_11 ? '1' : '0') . ($value_9 != $value_11 ? '1' : '0') . ($value_9 === $value_11 ? '1' : '0') . ($value_9 !== $value_11 ? '1' : '0') . ($value_9 < $value_11 ? '1' : '0') . ($value_9 <= $value_11 ? '1' : '0') . ($value_9 > $value_11 ? '1' : '0') . ($value_9 >= $value_11 ? '1' : '0'), ' ';
if ($value_9 < $value_11 || $value_9 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_11 && $value_9 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_11; $other_value = !($value_9 === $value_11); echo $compared_value + $other_value, "\n";
echo '9 12 ', ($value_9 == $value_12 ? '1' : '0') . ($value_9 != $value_12 ? '1' : '0') . ($value_9 === $value_12 ? '1' : '0') . ($value_9 !== $value_12 ? '1' : '0') . ($value_9 < $value_12 ? '1' : '0') . ($value_9 <= $value_12 ? '1' : '0') . ($value_9 > $value_12 ? '1' : '0') . ($value_9 >= $value_12 ? '1' : '0'), ' ';
if ($value_9 < $value_12 || $value_9 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_12 && $value_9 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_12; $other_value = !($value_9 === $value_12); echo $compared_value + $other_value, "\n";
echo '9 13 ', ($value_9 == $value_13 ? '1' : '0') . ($value_9 != $value_13 ? '1' : '0') . ($value_9 === $value_13 ? '1' : '0') . ($value_9 !== $value_13 ? '1' : '0') . ($value_9 < $value_13 ? '1' : '0') . ($value_9 <= $value_13 ? '1' : '0') . ($value_9 > $value_13 ? '1' : '0') . ($value_9 >= $value_13 ? '1' : '0'), ' ';
if ($value_9 < $value_13 || $value_9 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_13 && $value_9 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_13; $other_value = !($value_9 === $value_13); echo $compared_value + $other_value, "\n";
echo '9 14 ', ($value_9 == $value_14 ? '1' : '0') . ($value_9 != $value_14 ? '1' : '0') . ($value_9 === $value_14 ? '1' : '0') . ($value_9 !== $value_14 ? '1' : '0') . ($value_9 < $value_14 ? '1' : '0') . ($value_9 <= $value_14 ? '1' : '0') . ($value_9 > $value_14 ? '1' : '0') . ($value_9 >= $value_14 ? '1' : '0'), ' ';
if ($value_9 < $value_14 || $value_9 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_14 && $value_9 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_14; $other_value = !($value_9 === $value_14); echo $compared_value + $other_value, "\n";
echo '9 15 ', ($value_9 == $value_15 ? '1' : '0') . ($value_9 != $value_15 ? '1' : '0') . ($value_9 === $value_15 ? '1' : '0') . ($value_9 !== $value_15 ? '1' : '0') . ($value_9 < $value_15 ? '1' : '0') . ($value_9 <= $value_15 ? '1' : '0') . ($value_9 > $value_15 ? '1' : '0') . ($value_9 >= $value_15 ? '1' : '0'), ' ';
if ($value_9 < $value_15 || $value_9 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_15 && $value_9 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_15; $other_value = !($value_9 === $value_15); echo $compared_value + $other_value, "\n";
echo '9 16 ', ($value_9 == $value_16 ? '1' : '0') . ($value_9 != $value_16 ? '1' : '0') . ($value_9 === $value_16 ? '1' : '0') . ($value_9 !== $value_16 ? '1' : '0') . ($value_9 < $value_16 ? '1' : '0') . ($value_9 <= $value_16 ? '1' : '0') . ($value_9 > $value_16 ? '1' : '0') . ($value_9 >= $value_16 ? '1' : '0'), ' ';
if ($value_9 < $value_16 || $value_9 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_16 && $value_9 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_16; $other_value = !($value_9 === $value_16); echo $compared_value + $other_value, "\n";
echo '9 17 ', ($value_9 == $value_17 ? '1' : '0') . ($value_9 != $value_17 ? '1' : '0') . ($value_9 === $value_17 ? '1' : '0') . ($value_9 !== $value_17 ? '1' : '0') . ($value_9 < $value_17 ? '1' : '0') . ($value_9 <= $value_17 ? '1' : '0') . ($value_9 > $value_17 ? '1' : '0') . ($value_9 >= $value_17 ? '1' : '0'), ' ';
if ($value_9 < $value_17 || $value_9 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_17 && $value_9 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_17; $other_value = !($value_9 === $value_17); echo $compared_value + $other_value, "\n";
echo '9 18 ', ($value_9 == $value_18 ? '1' : '0') . ($value_9 != $value_18 ? '1' : '0') . ($value_9 === $value_18 ? '1' : '0') . ($value_9 !== $value_18 ? '1' : '0') . ($value_9 < $value_18 ? '1' : '0') . ($value_9 <= $value_18 ? '1' : '0') . ($value_9 > $value_18 ? '1' : '0') . ($value_9 >= $value_18 ? '1' : '0'), ' ';
if ($value_9 < $value_18 || $value_9 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_18 && $value_9 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_18; $other_value = !($value_9 === $value_18); echo $compared_value + $other_value, "\n";
echo '9 19 ', ($value_9 == $value_19 ? '1' : '0') . ($value_9 != $value_19 ? '1' : '0') . ($value_9 === $value_19 ? '1' : '0') . ($value_9 !== $value_19 ? '1' : '0') . ($value_9 < $value_19 ? '1' : '0') . ($value_9 <= $value_19 ? '1' : '0') . ($value_9 > $value_19 ? '1' : '0') . ($value_9 >= $value_19 ? '1' : '0'), ' ';
if ($value_9 < $value_19 || $value_9 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_19 && $value_9 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_19; $other_value = !($value_9 === $value_19); echo $compared_value + $other_value, "\n";
echo '9 20 ', ($value_9 == $value_20 ? '1' : '0') . ($value_9 != $value_20 ? '1' : '0') . ($value_9 === $value_20 ? '1' : '0') . ($value_9 !== $value_20 ? '1' : '0') . ($value_9 < $value_20 ? '1' : '0') . ($value_9 <= $value_20 ? '1' : '0') . ($value_9 > $value_20 ? '1' : '0') . ($value_9 >= $value_20 ? '1' : '0'), ' ';
if ($value_9 < $value_20 || $value_9 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_20 && $value_9 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_20; $other_value = !($value_9 === $value_20); echo $compared_value + $other_value, "\n";
echo '9 21 ', ($value_9 == $value_21 ? '1' : '0') . ($value_9 != $value_21 ? '1' : '0') . ($value_9 === $value_21 ? '1' : '0') . ($value_9 !== $value_21 ? '1' : '0') . ($value_9 < $value_21 ? '1' : '0') . ($value_9 <= $value_21 ? '1' : '0') . ($value_9 > $value_21 ? '1' : '0') . ($value_9 >= $value_21 ? '1' : '0'), ' ';
if ($value_9 < $value_21 || $value_9 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_21 && $value_9 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_21; $other_value = !($value_9 === $value_21); echo $compared_value + $other_value, "\n";
echo '9 22 ', ($value_9 == $value_22 ? '1' : '0') . ($value_9 != $value_22 ? '1' : '0') . ($value_9 === $value_22 ? '1' : '0') . ($value_9 !== $value_22 ? '1' : '0') . ($value_9 < $value_22 ? '1' : '0') . ($value_9 <= $value_22 ? '1' : '0') . ($value_9 > $value_22 ? '1' : '0') . ($value_9 >= $value_22 ? '1' : '0'), ' ';
if ($value_9 < $value_22 || $value_9 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_9 >= $value_22 && $value_9 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_9 <= $value_22; $other_value = !($value_9 === $value_22); echo $compared_value + $other_value, "\n";
echo '10 0 ', ($value_10 == $value_0 ? '1' : '0') . ($value_10 != $value_0 ? '1' : '0') . ($value_10 === $value_0 ? '1' : '0') . ($value_10 !== $value_0 ? '1' : '0') . ($value_10 < $value_0 ? '1' : '0') . ($value_10 <= $value_0 ? '1' : '0') . ($value_10 > $value_0 ? '1' : '0') . ($value_10 >= $value_0 ? '1' : '0'), ' ';
if ($value_10 < $value_0 || $value_10 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_0 && $value_10 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_0; $other_value = !($value_10 === $value_0); echo $compared_value + $other_value, "\n";
echo '10 1 ', ($value_10 == $value_1 ? '1' : '0') . ($value_10 != $value_1 ? '1' : '0') . ($value_10 === $value_1 ? '1' : '0') . ($value_10 !== $value_1 ? '1' : '0') . ($value_10 < $value_1 ? '1' : '0') . ($value_10 <= $value_1 ? '1' : '0') . ($value_10 > $value_1 ? '1' : '0') . ($value_10 >= $value_1 ? '1' : '0'), ' ';
if ($value_10 < $value_1 || $value_10 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_1 && $value_10 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_1; $other_value = !($value_10 === $value_1); echo $compared_value + $other_value, "\n";
echo '10 2 ', ($value_10 == $value_2 ? '1' : '0') . ($value_10 != $value_2 ? '1' : '0') . ($value_10 === $value_2 ? '1' : '0') . ($value_10 !== $value_2 ? '1' : '0') . ($value_10 < $value_2 ? '1' : '0') . ($value_10 <= $value_2 ? '1' : '0') . ($value_10 > $value_2 ? '1' : '0') . ($value_10 >= $value_2 ? '1' : '0'), ' ';
if ($value_10 < $value_2 || $value_10 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_2 && $value_10 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_2; $other_value = !($value_10 === $value_2); echo $compared_value + $other_value, "\n";
echo '10 3 ', ($value_10 == $value_3 ? '1' : '0') . ($value_10 != $value_3 ? '1' : '0') . ($value_10 === $value_3 ? '1' : '0') . ($value_10 !== $value_3 ? '1' : '0') . ($value_10 < $value_3 ? '1' : '0') . ($value_10 <= $value_3 ? '1' : '0') . ($value_10 > $value_3 ? '1' : '0') . ($value_10 >= $value_3 ? '1' : '0'), ' ';
if ($value_10 < $value_3 || $value_10 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_3 && $value_10 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_3; $other_value = !($value_10 === $value_3); echo $compared_value + $other_value, "\n";
echo '10 4 ', ($value_10 == $value_4 ? '1' : '0') . ($value_10 != $value_4 ? '1' : '0') . ($value_10 === $value_4 ? '1' : '0') . ($value_10 !== $value_4 ? '1' : '0') . ($value_10 < $value_4 ? '1' : '0') . ($value_10 <= $value_4 ? '1' : '0') . ($value_10 > $value_4 ? '1' : '0') . ($value_10 >= $value_4 ? '1' : '0'), ' ';
if ($value_10 < $value_4 || $value_10 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_4 && $value_10 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_4; $other_value = !($value_10 === $value_4); echo $compared_value + $other_value, "\n";
echo '10 5 ', ($value_10 == $value_5 ? '1' : '0') . ($value_10 != $value_5 ? '1' : '0') . ($value_10 === $value_5 ? '1' : '0') . ($value_10 !== $value_5 ? '1' : '0') . ($value_10 < $value_5 ? '1' : '0') . ($value_10 <= $value_5 ? '1' : '0') . ($value_10 > $value_5 ? '1' : '0') . ($value_10 >= $value_5 ? '1' : '0'), ' ';
if ($value_10 < $value_5 || $value_10 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_5 && $value_10 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_5; $other_value = !($value_10 === $value_5); echo $compared_value + $other_value, "\n";
echo '10 6 ', ($value_10 == $value_6 ? '1' : '0') . ($value_10 != $value_6 ? '1' : '0') . ($value_10 === $value_6 ? '1' : '0') . ($value_10 !== $value_6 ? '1' : '0') . ($value_10 < $value_6 ? '1' : '0') . ($value_10 <= $value_6 ? '1' : '0') . ($value_10 > $value_6 ? '1' : '0') . ($value_10 >= $value_6 ? '1' : '0'), ' ';
if ($value_10 < $value_6 || $value_10 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_6 && $value_10 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_6; $other_value = !($value_10 === $value_6); echo $compared_value + $other_value, "\n";
echo '10 7 ', ($value_10 == $value_7 ? '1' : '0') . ($value_10 != $value_7 ? '1' : '0') . ($value_10 === $value_7 ? '1' : '0') . ($value_10 !== $value_7 ? '1' : '0') . ($value_10 < $value_7 ? '1' : '0') . ($value_10 <= $value_7 ? '1' : '0') . ($value_10 > $value_7 ? '1' : '0') . ($value_10 >= $value_7 ? '1' : '0'), ' ';
if ($value_10 < $value_7 || $value_10 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_7 && $value_10 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_7; $other_value = !($value_10 === $value_7); echo $compared_value + $other_value, "\n";
echo '10 8 ', ($value_10 == $value_8 ? '1' : '0') . ($value_10 != $value_8 ? '1' : '0') . ($value_10 === $value_8 ? '1' : '0') . ($value_10 !== $value_8 ? '1' : '0') . ($value_10 < $value_8 ? '1' : '0') . ($value_10 <= $value_8 ? '1' : '0') . ($value_10 > $value_8 ? '1' : '0') . ($value_10 >= $value_8 ? '1' : '0'), ' ';
if ($value_10 < $value_8 || $value_10 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_8 && $value_10 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_8; $other_value = !($value_10 === $value_8); echo $compared_value + $other_value, "\n";
echo '10 9 ', ($value_10 == $value_9 ? '1' : '0') . ($value_10 != $value_9 ? '1' : '0') . ($value_10 === $value_9 ? '1' : '0') . ($value_10 !== $value_9 ? '1' : '0') . ($value_10 < $value_9 ? '1' : '0') . ($value_10 <= $value_9 ? '1' : '0') . ($value_10 > $value_9 ? '1' : '0') . ($value_10 >= $value_9 ? '1' : '0'), ' ';
if ($value_10 < $value_9 || $value_10 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_9 && $value_10 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_9; $other_value = !($value_10 === $value_9); echo $compared_value + $other_value, "\n";
echo '10 10 ', ($value_10 == $value_10 ? '1' : '0') . ($value_10 != $value_10 ? '1' : '0') . ($value_10 === $value_10 ? '1' : '0') . ($value_10 !== $value_10 ? '1' : '0') . ($value_10 < $value_10 ? '1' : '0') . ($value_10 <= $value_10 ? '1' : '0') . ($value_10 > $value_10 ? '1' : '0') . ($value_10 >= $value_10 ? '1' : '0'), ' ';
if ($value_10 < $value_10 || $value_10 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_10 && $value_10 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_10; $other_value = !($value_10 === $value_10); echo $compared_value + $other_value, "\n";
echo '10 11 ', ($value_10 == $value_11 ? '1' : '0') . ($value_10 != $value_11 ? '1' : '0') . ($value_10 === $value_11 ? '1' : '0') . ($value_10 !== $value_11 ? '1' : '0') . ($value_10 < $value_11 ? '1' : '0') . ($value_10 <= $value_11 ? '1' : '0') . ($value_10 > $value_11 ? '1' : '0') . ($value_10 >= $value_11 ? '1' : '0'), ' ';
if ($value_10 < $value_11 || $value_10 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_11 && $value_10 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_11; $other_value = !($value_10 === $value_11); echo $compared_value + $other_value, "\n";
echo '10 12 ', ($value_10 == $value_12 ? '1' : '0') . ($value_10 != $value_12 ? '1' : '0') . ($value_10 === $value_12 ? '1' : '0') . ($value_10 !== $value_12 ? '1' : '0') . ($value_10 < $value_12 ? '1' : '0') . ($value_10 <= $value_12 ? '1' : '0') . ($value_10 > $value_12 ? '1' : '0') . ($value_10 >= $value_12 ? '1' : '0'), ' ';
if ($value_10 < $value_12 || $value_10 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_12 && $value_10 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_12; $other_value = !($value_10 === $value_12); echo $compared_value + $other_value, "\n";
echo '10 13 ', ($value_10 == $value_13 ? '1' : '0') . ($value_10 != $value_13 ? '1' : '0') . ($value_10 === $value_13 ? '1' : '0') . ($value_10 !== $value_13 ? '1' : '0') . ($value_10 < $value_13 ? '1' : '0') . ($value_10 <= $value_13 ? '1' : '0') . ($value_10 > $value_13 ? '1' : '0') . ($value_10 >= $value_13 ? '1' : '0'), ' ';
if ($value_10 < $value_13 || $value_10 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_13 && $value_10 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_13; $other_value = !($value_10 === $value_13); echo $compared_value + $other_value, "\n";
echo '10 14 ', ($value_10 == $value_14 ? '1' : '0') . ($value_10 != $value_14 ? '1' : '0') . ($value_10 === $value_14 ? '1' : '0') . ($value_10 !== $value_14 ? '1' : '0') . ($value_10 < $value_14 ? '1' : '0') . ($value_10 <= $value_14 ? '1' : '0') . ($value_10 > $value_14 ? '1' : '0') . ($value_10 >= $value_14 ? '1' : '0'), ' ';
if ($value_10 < $value_14 || $value_10 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_14 && $value_10 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_14; $other_value = !($value_10 === $value_14); echo $compared_value + $other_value, "\n";
echo '10 15 ', ($value_10 == $value_15 ? '1' : '0') . ($value_10 != $value_15 ? '1' : '0') . ($value_10 === $value_15 ? '1' : '0') . ($value_10 !== $value_15 ? '1' : '0') . ($value_10 < $value_15 ? '1' : '0') . ($value_10 <= $value_15 ? '1' : '0') . ($value_10 > $value_15 ? '1' : '0') . ($value_10 >= $value_15 ? '1' : '0'), ' ';
if ($value_10 < $value_15 || $value_10 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_15 && $value_10 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_15; $other_value = !($value_10 === $value_15); echo $compared_value + $other_value, "\n";
echo '10 16 ', ($value_10 == $value_16 ? '1' : '0') . ($value_10 != $value_16 ? '1' : '0') . ($value_10 === $value_16 ? '1' : '0') . ($value_10 !== $value_16 ? '1' : '0') . ($value_10 < $value_16 ? '1' : '0') . ($value_10 <= $value_16 ? '1' : '0') . ($value_10 > $value_16 ? '1' : '0') . ($value_10 >= $value_16 ? '1' : '0'), ' ';
if ($value_10 < $value_16 || $value_10 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_16 && $value_10 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_16; $other_value = !($value_10 === $value_16); echo $compared_value + $other_value, "\n";
echo '10 17 ', ($value_10 == $value_17 ? '1' : '0') . ($value_10 != $value_17 ? '1' : '0') . ($value_10 === $value_17 ? '1' : '0') . ($value_10 !== $value_17 ? '1' : '0') . ($value_10 < $value_17 ? '1' : '0') . ($value_10 <= $value_17 ? '1' : '0') . ($value_10 > $value_17 ? '1' : '0') . ($value_10 >= $value_17 ? '1' : '0'), ' ';
if ($value_10 < $value_17 || $value_10 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_17 && $value_10 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_17; $other_value = !($value_10 === $value_17); echo $compared_value + $other_value, "\n";
echo '10 18 ', ($value_10 == $value_18 ? '1' : '0') . ($value_10 != $value_18 ? '1' : '0') . ($value_10 === $value_18 ? '1' : '0') . ($value_10 !== $value_18 ? '1' : '0') . ($value_10 < $value_18 ? '1' : '0') . ($value_10 <= $value_18 ? '1' : '0') . ($value_10 > $value_18 ? '1' : '0') . ($value_10 >= $value_18 ? '1' : '0'), ' ';
if ($value_10 < $value_18 || $value_10 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_18 && $value_10 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_18; $other_value = !($value_10 === $value_18); echo $compared_value + $other_value, "\n";
echo '10 19 ', ($value_10 == $value_19 ? '1' : '0') . ($value_10 != $value_19 ? '1' : '0') . ($value_10 === $value_19 ? '1' : '0') . ($value_10 !== $value_19 ? '1' : '0') . ($value_10 < $value_19 ? '1' : '0') . ($value_10 <= $value_19 ? '1' : '0') . ($value_10 > $value_19 ? '1' : '0') . ($value_10 >= $value_19 ? '1' : '0'), ' ';
if ($value_10 < $value_19 || $value_10 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_19 && $value_10 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_19; $other_value = !($value_10 === $value_19); echo $compared_value + $other_value, "\n";
echo '10 20 ', ($value_10 == $value_20 ? '1' : '0') . ($value_10 != $value_20 ? '1' : '0') . ($value_10 === $value_20 ? '1' : '0') . ($value_10 !== $value_20 ? '1' : '0') . ($value_10 < $value_20 ? '1' : '0') . ($value_10 <= $value_20 ? '1' : '0') . ($value_10 > $value_20 ? '1' : '0') . ($value_10 >= $value_20 ? '1' : '0'), ' ';
if ($value_10 < $value_20 || $value_10 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_20 && $value_10 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_20; $other_value = !($value_10 === $value_20); echo $compared_value + $other_value, "\n";
echo '10 21 ', ($value_10 == $value_21 ? '1' : '0') . ($value_10 != $value_21 ? '1' : '0') . ($value_10 === $value_21 ? '1' : '0') . ($value_10 !== $value_21 ? '1' : '0') . ($value_10 < $value_21 ? '1' : '0') . ($value_10 <= $value_21 ? '1' : '0') . ($value_10 > $value_21 ? '1' : '0') . ($value_10 >= $value_21 ? '1' : '0'), ' ';
if ($value_10 < $value_21 || $value_10 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_21 && $value_10 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_21; $other_value = !($value_10 === $value_21); echo $compared_value + $other_value, "\n";
echo '10 22 ', ($value_10 == $value_22 ? '1' : '0') . ($value_10 != $value_22 ? '1' : '0') . ($value_10 === $value_22 ? '1' : '0') . ($value_10 !== $value_22 ? '1' : '0') . ($value_10 < $value_22 ? '1' : '0') . ($value_10 <= $value_22 ? '1' : '0') . ($value_10 > $value_22 ? '1' : '0') . ($value_10 >= $value_22 ? '1' : '0'), ' ';
if ($value_10 < $value_22 || $value_10 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_10 >= $value_22 && $value_10 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_10 <= $value_22; $other_value = !($value_10 === $value_22); echo $compared_value + $other_value, "\n";
echo '11 0 ', ($value_11 == $value_0 ? '1' : '0') . ($value_11 != $value_0 ? '1' : '0') . ($value_11 === $value_0 ? '1' : '0') . ($value_11 !== $value_0 ? '1' : '0') . ($value_11 < $value_0 ? '1' : '0') . ($value_11 <= $value_0 ? '1' : '0') . ($value_11 > $value_0 ? '1' : '0') . ($value_11 >= $value_0 ? '1' : '0'), ' ';
if ($value_11 < $value_0 || $value_11 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_0 && $value_11 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_0; $other_value = !($value_11 === $value_0); echo $compared_value + $other_value, "\n";
echo '11 1 ', ($value_11 == $value_1 ? '1' : '0') . ($value_11 != $value_1 ? '1' : '0') . ($value_11 === $value_1 ? '1' : '0') . ($value_11 !== $value_1 ? '1' : '0') . ($value_11 < $value_1 ? '1' : '0') . ($value_11 <= $value_1 ? '1' : '0') . ($value_11 > $value_1 ? '1' : '0') . ($value_11 >= $value_1 ? '1' : '0'), ' ';
if ($value_11 < $value_1 || $value_11 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_1 && $value_11 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_1; $other_value = !($value_11 === $value_1); echo $compared_value + $other_value, "\n";
echo '11 2 ', ($value_11 == $value_2 ? '1' : '0') . ($value_11 != $value_2 ? '1' : '0') . ($value_11 === $value_2 ? '1' : '0') . ($value_11 !== $value_2 ? '1' : '0') . ($value_11 < $value_2 ? '1' : '0') . ($value_11 <= $value_2 ? '1' : '0') . ($value_11 > $value_2 ? '1' : '0') . ($value_11 >= $value_2 ? '1' : '0'), ' ';
if ($value_11 < $value_2 || $value_11 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_2 && $value_11 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_2; $other_value = !($value_11 === $value_2); echo $compared_value + $other_value, "\n";
echo '11 3 ', ($value_11 == $value_3 ? '1' : '0') . ($value_11 != $value_3 ? '1' : '0') . ($value_11 === $value_3 ? '1' : '0') . ($value_11 !== $value_3 ? '1' : '0') . ($value_11 < $value_3 ? '1' : '0') . ($value_11 <= $value_3 ? '1' : '0') . ($value_11 > $value_3 ? '1' : '0') . ($value_11 >= $value_3 ? '1' : '0'), ' ';
if ($value_11 < $value_3 || $value_11 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_3 && $value_11 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_3; $other_value = !($value_11 === $value_3); echo $compared_value + $other_value, "\n";
echo '11 4 ', ($value_11 == $value_4 ? '1' : '0') . ($value_11 != $value_4 ? '1' : '0') . ($value_11 === $value_4 ? '1' : '0') . ($value_11 !== $value_4 ? '1' : '0') . ($value_11 < $value_4 ? '1' : '0') . ($value_11 <= $value_4 ? '1' : '0') . ($value_11 > $value_4 ? '1' : '0') . ($value_11 >= $value_4 ? '1' : '0'), ' ';
if ($value_11 < $value_4 || $value_11 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_4 && $value_11 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_4; $other_value = !($value_11 === $value_4); echo $compared_value + $other_value, "\n";
echo '11 5 ', ($value_11 == $value_5 ? '1' : '0') . ($value_11 != $value_5 ? '1' : '0') . ($value_11 === $value_5 ? '1' : '0') . ($value_11 !== $value_5 ? '1' : '0') . ($value_11 < $value_5 ? '1' : '0') . ($value_11 <= $value_5 ? '1' : '0') . ($value_11 > $value_5 ? '1' : '0') . ($value_11 >= $value_5 ? '1' : '0'), ' ';
if ($value_11 < $value_5 || $value_11 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_5 && $value_11 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_5; $other_value = !($value_11 === $value_5); echo $compared_value + $other_value, "\n";
echo '11 6 ', ($value_11 == $value_6 ? '1' : '0') . ($value_11 != $value_6 ? '1' : '0') . ($value_11 === $value_6 ? '1' : '0') . ($value_11 !== $value_6 ? '1' : '0') . ($value_11 < $value_6 ? '1' : '0') . ($value_11 <= $value_6 ? '1' : '0') . ($value_11 > $value_6 ? '1' : '0') . ($value_11 >= $value_6 ? '1' : '0'), ' ';
if ($value_11 < $value_6 || $value_11 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_6 && $value_11 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_6; $other_value = !($value_11 === $value_6); echo $compared_value + $other_value, "\n";
echo '11 7 ', ($value_11 == $value_7 ? '1' : '0') . ($value_11 != $value_7 ? '1' : '0') . ($value_11 === $value_7 ? '1' : '0') . ($value_11 !== $value_7 ? '1' : '0') . ($value_11 < $value_7 ? '1' : '0') . ($value_11 <= $value_7 ? '1' : '0') . ($value_11 > $value_7 ? '1' : '0') . ($value_11 >= $value_7 ? '1' : '0'), ' ';
if ($value_11 < $value_7 || $value_11 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_7 && $value_11 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_7; $other_value = !($value_11 === $value_7); echo $compared_value + $other_value, "\n";
echo '11 8 ', ($value_11 == $value_8 ? '1' : '0') . ($value_11 != $value_8 ? '1' : '0') . ($value_11 === $value_8 ? '1' : '0') . ($value_11 !== $value_8 ? '1' : '0') . ($value_11 < $value_8 ? '1' : '0') . ($value_11 <= $value_8 ? '1' : '0') . ($value_11 > $value_8 ? '1' : '0') . ($value_11 >= $value_8 ? '1' : '0'), ' ';
if ($value_11 < $value_8 || $value_11 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_8 && $value_11 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_8; $other_value = !($value_11 === $value_8); echo $compared_value + $other_value, "\n";
echo '11 9 ', ($value_11 == $value_9 ? '1' : '0') . ($value_11 != $value_9 ? '1' : '0') . ($value_11 === $value_9 ? '1' : '0') . ($value_11 !== $value_9 ? '1' : '0') . ($value_11 < $value_9 ? '1' : '0') . ($value_11 <= $value_9 ? '1' : '0') . ($value_11 > $value_9 ? '1' : '0') . ($value_11 >= $value_9 ? '1' : '0'), ' ';
if ($value_11 < $value_9 || $value_11 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_9 && $value_11 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_9; $other_value = !($value_11 === $value_9); echo $compared_value + $other_value, "\n";
echo '11 10 ', ($value_11 == $value_10 ? '1' : '0') . ($value_11 != $value_10 ? '1' : '0') . ($value_11 === $value_10 ? '1' : '0') . ($value_11 !== $value_10 ? '1' : '0') . ($value_11 < $value_10 ? '1' : '0') . ($value_11 <= $value_10 ? '1' : '0') . ($value_11 > $value_10 ? '1' : '0') . ($value_11 >= $value_10 ? '1' : '0'), ' ';
if ($value_11 < $value_10 || $value_11 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_10 && $value_11 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_10; $other_value = !($value_11 === $value_10); echo $compared_value + $other_value, "\n";
echo '11 11 ', ($value_11 == $value_11 ? '1' : '0') . ($value_11 != $value_11 ? '1' : '0') . ($value_11 === $value_11 ? '1' : '0') . ($value_11 !== $value_11 ? '1' : '0') . ($value_11 < $value_11 ? '1' : '0') . ($value_11 <= $value_11 ? '1' : '0') . ($value_11 > $value_11 ? '1' : '0') . ($value_11 >= $value_11 ? '1' : '0'), ' ';
if ($value_11 < $value_11 || $value_11 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_11 && $value_11 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_11; $other_value = !($value_11 === $value_11); echo $compared_value + $other_value, "\n";
echo '11 12 ', ($value_11 == $value_12 ? '1' : '0') . ($value_11 != $value_12 ? '1' : '0') . ($value_11 === $value_12 ? '1' : '0') . ($value_11 !== $value_12 ? '1' : '0') . ($value_11 < $value_12 ? '1' : '0') . ($value_11 <= $value_12 ? '1' : '0') . ($value_11 > $value_12 ? '1' : '0') . ($value_11 >= $value_12 ? '1' : '0'), ' ';
if ($value_11 < $value_12 || $value_11 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_12 && $value_11 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_12; $other_value = !($value_11 === $value_12); echo $compared_value + $other_value, "\n";
echo '11 13 ', ($value_11 == $value_13 ? '1' : '0') . ($value_11 != $value_13 ? '1' : '0') . ($value_11 === $value_13 ? '1' : '0') . ($value_11 !== $value_13 ? '1' : '0') . ($value_11 < $value_13 ? '1' : '0') . ($value_11 <= $value_13 ? '1' : '0') . ($value_11 > $value_13 ? '1' : '0') . ($value_11 >= $value_13 ? '1' : '0'), ' ';
if ($value_11 < $value_13 || $value_11 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_13 && $value_11 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_13; $other_value = !($value_11 === $value_13); echo $compared_value + $other_value, "\n";
echo '11 14 ', ($value_11 == $value_14 ? '1' : '0') . ($value_11 != $value_14 ? '1' : '0') . ($value_11 === $value_14 ? '1' : '0') . ($value_11 !== $value_14 ? '1' : '0') . ($value_11 < $value_14 ? '1' : '0') . ($value_11 <= $value_14 ? '1' : '0') . ($value_11 > $value_14 ? '1' : '0') . ($value_11 >= $value_14 ? '1' : '0'), ' ';
if ($value_11 < $value_14 || $value_11 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_14 && $value_11 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_14; $other_value = !($value_11 === $value_14); echo $compared_value + $other_value, "\n";
echo '11 15 ', ($value_11 == $value_15 ? '1' : '0') . ($value_11 != $value_15 ? '1' : '0') . ($value_11 === $value_15 ? '1' : '0') . ($value_11 !== $value_15 ? '1' : '0') . ($value_11 < $value_15 ? '1' : '0') . ($value_11 <= $value_15 ? '1' : '0') . ($value_11 > $value_15 ? '1' : '0') . ($value_11 >= $value_15 ? '1' : '0'), ' ';
if ($value_11 < $value_15 || $value_11 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_15 && $value_11 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_15; $other_value = !($value_11 === $value_15); echo $compared_value + $other_value, "\n";
echo '11 16 ', ($value_11 == $value_16 ? '1' : '0') . ($value_11 != $value_16 ? '1' : '0') . ($value_11 === $value_16 ? '1' : '0') . ($value_11 !== $value_16 ? '1' : '0') . ($value_11 < $value_16 ? '1' : '0') . ($value_11 <= $value_16 ? '1' : '0') . ($value_11 > $value_16 ? '1' : '0') . ($value_11 >= $value_16 ? '1' : '0'), ' ';
if ($value_11 < $value_16 || $value_11 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_16 && $value_11 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_16; $other_value = !($value_11 === $value_16); echo $compared_value + $other_value, "\n";
echo '11 17 ', ($value_11 == $value_17 ? '1' : '0') . ($value_11 != $value_17 ? '1' : '0') . ($value_11 === $value_17 ? '1' : '0') . ($value_11 !== $value_17 ? '1' : '0') . ($value_11 < $value_17 ? '1' : '0') . ($value_11 <= $value_17 ? '1' : '0') . ($value_11 > $value_17 ? '1' : '0') . ($value_11 >= $value_17 ? '1' : '0'), ' ';
if ($value_11 < $value_17 || $value_11 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_17 && $value_11 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_17; $other_value = !($value_11 === $value_17); echo $compared_value + $other_value, "\n";
echo '11 18 ', ($value_11 == $value_18 ? '1' : '0') . ($value_11 != $value_18 ? '1' : '0') . ($value_11 === $value_18 ? '1' : '0') . ($value_11 !== $value_18 ? '1' : '0') . ($value_11 < $value_18 ? '1' : '0') . ($value_11 <= $value_18 ? '1' : '0') . ($value_11 > $value_18 ? '1' : '0') . ($value_11 >= $value_18 ? '1' : '0'), ' ';
if ($value_11 < $value_18 || $value_11 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_18 && $value_11 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_18; $other_value = !($value_11 === $value_18); echo $compared_value + $other_value, "\n";
echo '11 19 ', ($value_11 == $value_19 ? '1' : '0') . ($value_11 != $value_19 ? '1' : '0') . ($value_11 === $value_19 ? '1' : '0') . ($value_11 !== $value_19 ? '1' : '0') . ($value_11 < $value_19 ? '1' : '0') . ($value_11 <= $value_19 ? '1' : '0') . ($value_11 > $value_19 ? '1' : '0') . ($value_11 >= $value_19 ? '1' : '0'), ' ';
if ($value_11 < $value_19 || $value_11 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_19 && $value_11 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_19; $other_value = !($value_11 === $value_19); echo $compared_value + $other_value, "\n";
echo '11 20 ', ($value_11 == $value_20 ? '1' : '0') . ($value_11 != $value_20 ? '1' : '0') . ($value_11 === $value_20 ? '1' : '0') . ($value_11 !== $value_20 ? '1' : '0') . ($value_11 < $value_20 ? '1' : '0') . ($value_11 <= $value_20 ? '1' : '0') . ($value_11 > $value_20 ? '1' : '0') . ($value_11 >= $value_20 ? '1' : '0'), ' ';
if ($value_11 < $value_20 || $value_11 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_20 && $value_11 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_20; $other_value = !($value_11 === $value_20); echo $compared_value + $other_value, "\n";
echo '11 21 ', ($value_11 == $value_21 ? '1' : '0') . ($value_11 != $value_21 ? '1' : '0') . ($value_11 === $value_21 ? '1' : '0') . ($value_11 !== $value_21 ? '1' : '0') . ($value_11 < $value_21 ? '1' : '0') . ($value_11 <= $value_21 ? '1' : '0') . ($value_11 > $value_21 ? '1' : '0') . ($value_11 >= $value_21 ? '1' : '0'), ' ';
if ($value_11 < $value_21 || $value_11 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_21 && $value_11 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_21; $other_value = !($value_11 === $value_21); echo $compared_value + $other_value, "\n";
echo '11 22 ', ($value_11 == $value_22 ? '1' : '0') . ($value_11 != $value_22 ? '1' : '0') . ($value_11 === $value_22 ? '1' : '0') . ($value_11 !== $value_22 ? '1' : '0') . ($value_11 < $value_22 ? '1' : '0') . ($value_11 <= $value_22 ? '1' : '0') . ($value_11 > $value_22 ? '1' : '0') . ($value_11 >= $value_22 ? '1' : '0'), ' ';
if ($value_11 < $value_22 || $value_11 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_11 >= $value_22 && $value_11 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_11 <= $value_22; $other_value = !($value_11 === $value_22); echo $compared_value + $other_value, "\n";
echo '12 0 ', ($value_12 == $value_0 ? '1' : '0') . ($value_12 != $value_0 ? '1' : '0') . ($value_12 === $value_0 ? '1' : '0') . ($value_12 !== $value_0 ? '1' : '0') . ($value_12 < $value_0 ? '1' : '0') . ($value_12 <= $value_0 ? '1' : '0') . ($value_12 > $value_0 ? '1' : '0') . ($value_12 >= $value_0 ? '1' : '0'), ' ';
if ($value_12 < $value_0 || $value_12 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_0 && $value_12 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_0; $other_value = !($value_12 === $value_0); echo $compared_value + $other_value, "\n";
echo '12 1 ', ($value_12 == $value_1 ? '1' : '0') . ($value_12 != $value_1 ? '1' : '0') . ($value_12 === $value_1 ? '1' : '0') . ($value_12 !== $value_1 ? '1' : '0') . ($value_12 < $value_1 ? '1' : '0') . ($value_12 <= $value_1 ? '1' : '0') . ($value_12 > $value_1 ? '1' : '0') . ($value_12 >= $value_1 ? '1' : '0'), ' ';
if ($value_12 < $value_1 || $value_12 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_1 && $value_12 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_1; $other_value = !($value_12 === $value_1); echo $compared_value + $other_value, "\n";
echo '12 2 ', ($value_12 == $value_2 ? '1' : '0') . ($value_12 != $value_2 ? '1' : '0') . ($value_12 === $value_2 ? '1' : '0') . ($value_12 !== $value_2 ? '1' : '0') . ($value_12 < $value_2 ? '1' : '0') . ($value_12 <= $value_2 ? '1' : '0') . ($value_12 > $value_2 ? '1' : '0') . ($value_12 >= $value_2 ? '1' : '0'), ' ';
if ($value_12 < $value_2 || $value_12 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_2 && $value_12 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_2; $other_value = !($value_12 === $value_2); echo $compared_value + $other_value, "\n";
echo '12 3 ', ($value_12 == $value_3 ? '1' : '0') . ($value_12 != $value_3 ? '1' : '0') . ($value_12 === $value_3 ? '1' : '0') . ($value_12 !== $value_3 ? '1' : '0') . ($value_12 < $value_3 ? '1' : '0') . ($value_12 <= $value_3 ? '1' : '0') . ($value_12 > $value_3 ? '1' : '0') . ($value_12 >= $value_3 ? '1' : '0'), ' ';
if ($value_12 < $value_3 || $value_12 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_3 && $value_12 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_3; $other_value = !($value_12 === $value_3); echo $compared_value + $other_value, "\n";
echo '12 4 ', ($value_12 == $value_4 ? '1' : '0') . ($value_12 != $value_4 ? '1' : '0') . ($value_12 === $value_4 ? '1' : '0') . ($value_12 !== $value_4 ? '1' : '0') . ($value_12 < $value_4 ? '1' : '0') . ($value_12 <= $value_4 ? '1' : '0') . ($value_12 > $value_4 ? '1' : '0') . ($value_12 >= $value_4 ? '1' : '0'), ' ';
if ($value_12 < $value_4 || $value_12 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_4 && $value_12 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_4; $other_value = !($value_12 === $value_4); echo $compared_value + $other_value, "\n";
echo '12 5 ', ($value_12 == $value_5 ? '1' : '0') . ($value_12 != $value_5 ? '1' : '0') . ($value_12 === $value_5 ? '1' : '0') . ($value_12 !== $value_5 ? '1' : '0') . ($value_12 < $value_5 ? '1' : '0') . ($value_12 <= $value_5 ? '1' : '0') . ($value_12 > $value_5 ? '1' : '0') . ($value_12 >= $value_5 ? '1' : '0'), ' ';
if ($value_12 < $value_5 || $value_12 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_5 && $value_12 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_5; $other_value = !($value_12 === $value_5); echo $compared_value + $other_value, "\n";
echo '12 6 ', ($value_12 == $value_6 ? '1' : '0') . ($value_12 != $value_6 ? '1' : '0') . ($value_12 === $value_6 ? '1' : '0') . ($value_12 !== $value_6 ? '1' : '0') . ($value_12 < $value_6 ? '1' : '0') . ($value_12 <= $value_6 ? '1' : '0') . ($value_12 > $value_6 ? '1' : '0') . ($value_12 >= $value_6 ? '1' : '0'), ' ';
if ($value_12 < $value_6 || $value_12 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_6 && $value_12 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_6; $other_value = !($value_12 === $value_6); echo $compared_value + $other_value, "\n";
echo '12 7 ', ($value_12 == $value_7 ? '1' : '0') . ($value_12 != $value_7 ? '1' : '0') . ($value_12 === $value_7 ? '1' : '0') . ($value_12 !== $value_7 ? '1' : '0') . ($value_12 < $value_7 ? '1' : '0') . ($value_12 <= $value_7 ? '1' : '0') . ($value_12 > $value_7 ? '1' : '0') . ($value_12 >= $value_7 ? '1' : '0'), ' ';
if ($value_12 < $value_7 || $value_12 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_7 && $value_12 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_7; $other_value = !($value_12 === $value_7); echo $compared_value + $other_value, "\n";
echo '12 8 ', ($value_12 == $value_8 ? '1' : '0') . ($value_12 != $value_8 ? '1' : '0') . ($value_12 === $value_8 ? '1' : '0') . ($value_12 !== $value_8 ? '1' : '0') . ($value_12 < $value_8 ? '1' : '0') . ($value_12 <= $value_8 ? '1' : '0') . ($value_12 > $value_8 ? '1' : '0') . ($value_12 >= $value_8 ? '1' : '0'), ' ';
if ($value_12 < $value_8 || $value_12 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_8 && $value_12 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_8; $other_value = !($value_12 === $value_8); echo $compared_value + $other_value, "\n";
echo '12 9 ', ($value_12 == $value_9 ? '1' : '0') . ($value_12 != $value_9 ? '1' : '0') . ($value_12 === $value_9 ? '1' : '0') . ($value_12 !== $value_9 ? '1' : '0') . ($value_12 < $value_9 ? '1' : '0') . ($value_12 <= $value_9 ? '1' : '0') . ($value_12 > $value_9 ? '1' : '0') . ($value_12 >= $value_9 ? '1' : '0'), ' ';
if ($value_12 < $value_9 || $value_12 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_9 && $value_12 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_9; $other_value = !($value_12 === $value_9); echo $compared_value + $other_value, "\n";
echo '12 10 ', ($value_12 == $value_10 ? '1' : '0') . ($value_12 != $value_10 ? '1' : '0') . ($value_12 === $value_10 ? '1' : '0') . ($value_12 !== $value_10 ? '1' : '0') . ($value_12 < $value_10 ? '1' : '0') . ($value_12 <= $value_10 ? '1' : '0') . ($value_12 > $value_10 ? '1' : '0') . ($value_12 >= $value_10 ? '1' : '0'), ' ';
if ($value_12 < $value_10 || $value_12 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_10 && $value_12 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_10; $other_value = !($value_12 === $value_10); echo $compared_value + $other_value, "\n";
echo '12 11 ', ($value_12 == $value_11 ? '1' : '0') . ($value_12 != $value_11 ? '1' : '0') . ($value_12 === $value_11 ? '1' : '0') . ($value_12 !== $value_11 ? '1' : '0') . ($value_12 < $value_11 ? '1' : '0') . ($value_12 <= $value_11 ? '1' : '0') . ($value_12 > $value_11 ? '1' : '0') . ($value_12 >= $value_11 ? '1' : '0'), ' ';
if ($value_12 < $value_11 || $value_12 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_11 && $value_12 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_11; $other_value = !($value_12 === $value_11); echo $compared_value + $other_value, "\n";
echo '12 12 ', ($value_12 == $value_12 ? '1' : '0') . ($value_12 != $value_12 ? '1' : '0') . ($value_12 === $value_12 ? '1' : '0') . ($value_12 !== $value_12 ? '1' : '0') . ($value_12 < $value_12 ? '1' : '0') . ($value_12 <= $value_12 ? '1' : '0') . ($value_12 > $value_12 ? '1' : '0') . ($value_12 >= $value_12 ? '1' : '0'), ' ';
if ($value_12 < $value_12 || $value_12 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_12 && $value_12 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_12; $other_value = !($value_12 === $value_12); echo $compared_value + $other_value, "\n";
echo '12 13 ', ($value_12 == $value_13 ? '1' : '0') . ($value_12 != $value_13 ? '1' : '0') . ($value_12 === $value_13 ? '1' : '0') . ($value_12 !== $value_13 ? '1' : '0') . ($value_12 < $value_13 ? '1' : '0') . ($value_12 <= $value_13 ? '1' : '0') . ($value_12 > $value_13 ? '1' : '0') . ($value_12 >= $value_13 ? '1' : '0'), ' ';
if ($value_12 < $value_13 || $value_12 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_13 && $value_12 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_13; $other_value = !($value_12 === $value_13); echo $compared_value + $other_value, "\n";
echo '12 14 ', ($value_12 == $value_14 ? '1' : '0') . ($value_12 != $value_14 ? '1' : '0') . ($value_12 === $value_14 ? '1' : '0') . ($value_12 !== $value_14 ? '1' : '0') . ($value_12 < $value_14 ? '1' : '0') . ($value_12 <= $value_14 ? '1' : '0') . ($value_12 > $value_14 ? '1' : '0') . ($value_12 >= $value_14 ? '1' : '0'), ' ';
if ($value_12 < $value_14 || $value_12 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_14 && $value_12 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_14; $other_value = !($value_12 === $value_14); echo $compared_value + $other_value, "\n";
echo '12 15 ', ($value_12 == $value_15 ? '1' : '0') . ($value_12 != $value_15 ? '1' : '0') . ($value_12 === $value_15 ? '1' : '0') . ($value_12 !== $value_15 ? '1' : '0') . ($value_12 < $value_15 ? '1' : '0') . ($value_12 <= $value_15 ? '1' : '0') . ($value_12 > $value_15 ? '1' : '0') . ($value_12 >= $value_15 ? '1' : '0'), ' ';
if ($value_12 < $value_15 || $value_12 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_15 && $value_12 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_15; $other_value = !($value_12 === $value_15); echo $compared_value + $other_value, "\n";
echo '12 16 ', ($value_12 == $value_16 ? '1' : '0') . ($value_12 != $value_16 ? '1' : '0') . ($value_12 === $value_16 ? '1' : '0') . ($value_12 !== $value_16 ? '1' : '0') . ($value_12 < $value_16 ? '1' : '0') . ($value_12 <= $value_16 ? '1' : '0') . ($value_12 > $value_16 ? '1' : '0') . ($value_12 >= $value_16 ? '1' : '0'), ' ';
if ($value_12 < $value_16 || $value_12 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_16 && $value_12 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_16; $other_value = !($value_12 === $value_16); echo $compared_value + $other_value, "\n";
echo '12 17 ', ($value_12 == $value_17 ? '1' : '0') . ($value_12 != $value_17 ? '1' : '0') . ($value_12 === $value_17 ? '1' : '0') . ($value_12 !== $value_17 ? '1' : '0') . ($value_12 < $value_17 ? '1' : '0') . ($value_12 <= $value_17 ? '1' : '0') . ($value_12 > $value_17 ? '1' : '0') . ($value_12 >= $value_17 ? '1' : '0'), ' ';
if ($value_12 < $value_17 || $value_12 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_17 && $value_12 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_17; $other_value = !($value_12 === $value_17); echo $compared_value + $other_value, "\n";
echo '12 18 ', ($value_12 == $value_18 ? '1' : '0') . ($value_12 != $value_18 ? '1' : '0') . ($value_12 === $value_18 ? '1' : '0') . ($value_12 !== $value_18 ? '1' : '0') . ($value_12 < $value_18 ? '1' : '0') . ($value_12 <= $value_18 ? '1' : '0') . ($value_12 > $value_18 ? '1' : '0') . ($value_12 >= $value_18 ? '1' : '0'), ' ';
if ($value_12 < $value_18 || $value_12 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_18 && $value_12 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_18; $other_value = !($value_12 === $value_18); echo $compared_value + $other_value, "\n";
echo '12 19 ', ($value_12 == $value_19 ? '1' : '0') . ($value_12 != $value_19 ? '1' : '0') . ($value_12 === $value_19 ? '1' : '0') . ($value_12 !== $value_19 ? '1' : '0') . ($value_12 < $value_19 ? '1' : '0') . ($value_12 <= $value_19 ? '1' : '0') . ($value_12 > $value_19 ? '1' : '0') . ($value_12 >= $value_19 ? '1' : '0'), ' ';
if ($value_12 < $value_19 || $value_12 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_19 && $value_12 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_19; $other_value = !($value_12 === $value_19); echo $compared_value + $other_value, "\n";
echo '12 20 ', ($value_12 == $value_20 ? '1' : '0') . ($value_12 != $value_20 ? '1' : '0') . ($value_12 === $value_20 ? '1' : '0') . ($value_12 !== $value_20 ? '1' : '0') . ($value_12 < $value_20 ? '1' : '0') . ($value_12 <= $value_20 ? '1' : '0') . ($value_12 > $value_20 ? '1' : '0') . ($value_12 >= $value_20 ? '1' : '0'), ' ';
if ($value_12 < $value_20 || $value_12 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_20 && $value_12 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_20; $other_value = !($value_12 === $value_20); echo $compared_value + $other_value, "\n";
echo '12 21 ', ($value_12 == $value_21 ? '1' : '0') . ($value_12 != $value_21 ? '1' : '0') . ($value_12 === $value_21 ? '1' : '0') . ($value_12 !== $value_21 ? '1' : '0') . ($value_12 < $value_21 ? '1' : '0') . ($value_12 <= $value_21 ? '1' : '0') . ($value_12 > $value_21 ? '1' : '0') . ($value_12 >= $value_21 ? '1' : '0'), ' ';
if ($value_12 < $value_21 || $value_12 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_21 && $value_12 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_21; $other_value = !($value_12 === $value_21); echo $compared_value + $other_value, "\n";
echo '12 22 ', ($value_12 == $value_22 ? '1' : '0') . ($value_12 != $value_22 ? '1' : '0') . ($value_12 === $value_22 ? '1' : '0') . ($value_12 !== $value_22 ? '1' : '0') . ($value_12 < $value_22 ? '1' : '0') . ($value_12 <= $value_22 ? '1' : '0') . ($value_12 > $value_22 ? '1' : '0') . ($value_12 >= $value_22 ? '1' : '0'), ' ';
if ($value_12 < $value_22 || $value_12 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_12 >= $value_22 && $value_12 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_12 <= $value_22; $other_value = !($value_12 === $value_22); echo $compared_value + $other_value, "\n";
echo '13 0 ', ($value_13 == $value_0 ? '1' : '0') . ($value_13 != $value_0 ? '1' : '0') . ($value_13 === $value_0 ? '1' : '0') . ($value_13 !== $value_0 ? '1' : '0') . ($value_13 < $value_0 ? '1' : '0') . ($value_13 <= $value_0 ? '1' : '0') . ($value_13 > $value_0 ? '1' : '0') . ($value_13 >= $value_0 ? '1' : '0'), ' ';
if ($value_13 < $value_0 || $value_13 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_0 && $value_13 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_0; $other_value = !($value_13 === $value_0); echo $compared_value + $other_value, "\n";
echo '13 1 ', ($value_13 == $value_1 ? '1' : '0') . ($value_13 != $value_1 ? '1' : '0') . ($value_13 === $value_1 ? '1' : '0') . ($value_13 !== $value_1 ? '1' : '0') . ($value_13 < $value_1 ? '1' : '0') . ($value_13 <= $value_1 ? '1' : '0') . ($value_13 > $value_1 ? '1' : '0') . ($value_13 >= $value_1 ? '1' : '0'), ' ';
if ($value_13 < $value_1 || $value_13 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_1 && $value_13 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_1; $other_value = !($value_13 === $value_1); echo $compared_value + $other_value, "\n";
echo '13 2 ', ($value_13 == $value_2 ? '1' : '0') . ($value_13 != $value_2 ? '1' : '0') . ($value_13 === $value_2 ? '1' : '0') . ($value_13 !== $value_2 ? '1' : '0') . ($value_13 < $value_2 ? '1' : '0') . ($value_13 <= $value_2 ? '1' : '0') . ($value_13 > $value_2 ? '1' : '0') . ($value_13 >= $value_2 ? '1' : '0'), ' ';
if ($value_13 < $value_2 || $value_13 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_2 && $value_13 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_2; $other_value = !($value_13 === $value_2); echo $compared_value + $other_value, "\n";
echo '13 3 ', ($value_13 == $value_3 ? '1' : '0') . ($value_13 != $value_3 ? '1' : '0') . ($value_13 === $value_3 ? '1' : '0') . ($value_13 !== $value_3 ? '1' : '0') . ($value_13 < $value_3 ? '1' : '0') . ($value_13 <= $value_3 ? '1' : '0') . ($value_13 > $value_3 ? '1' : '0') . ($value_13 >= $value_3 ? '1' : '0'), ' ';
if ($value_13 < $value_3 || $value_13 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_3 && $value_13 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_3; $other_value = !($value_13 === $value_3); echo $compared_value + $other_value, "\n";
echo '13 4 ', ($value_13 == $value_4 ? '1' : '0') . ($value_13 != $value_4 ? '1' : '0') . ($value_13 === $value_4 ? '1' : '0') . ($value_13 !== $value_4 ? '1' : '0') . ($value_13 < $value_4 ? '1' : '0') . ($value_13 <= $value_4 ? '1' : '0') . ($value_13 > $value_4 ? '1' : '0') . ($value_13 >= $value_4 ? '1' : '0'), ' ';
if ($value_13 < $value_4 || $value_13 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_4 && $value_13 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_4; $other_value = !($value_13 === $value_4); echo $compared_value + $other_value, "\n";
echo '13 5 ', ($value_13 == $value_5 ? '1' : '0') . ($value_13 != $value_5 ? '1' : '0') . ($value_13 === $value_5 ? '1' : '0') . ($value_13 !== $value_5 ? '1' : '0') . ($value_13 < $value_5 ? '1' : '0') . ($value_13 <= $value_5 ? '1' : '0') . ($value_13 > $value_5 ? '1' : '0') . ($value_13 >= $value_5 ? '1' : '0'), ' ';
if ($value_13 < $value_5 || $value_13 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_5 && $value_13 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_5; $other_value = !($value_13 === $value_5); echo $compared_value + $other_value, "\n";
echo '13 6 ', ($value_13 == $value_6 ? '1' : '0') . ($value_13 != $value_6 ? '1' : '0') . ($value_13 === $value_6 ? '1' : '0') . ($value_13 !== $value_6 ? '1' : '0') . ($value_13 < $value_6 ? '1' : '0') . ($value_13 <= $value_6 ? '1' : '0') . ($value_13 > $value_6 ? '1' : '0') . ($value_13 >= $value_6 ? '1' : '0'), ' ';
if ($value_13 < $value_6 || $value_13 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_6 && $value_13 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_6; $other_value = !($value_13 === $value_6); echo $compared_value + $other_value, "\n";
echo '13 7 ', ($value_13 == $value_7 ? '1' : '0') . ($value_13 != $value_7 ? '1' : '0') . ($value_13 === $value_7 ? '1' : '0') . ($value_13 !== $value_7 ? '1' : '0') . ($value_13 < $value_7 ? '1' : '0') . ($value_13 <= $value_7 ? '1' : '0') . ($value_13 > $value_7 ? '1' : '0') . ($value_13 >= $value_7 ? '1' : '0'), ' ';
if ($value_13 < $value_7 || $value_13 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_7 && $value_13 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_7; $other_value = !($value_13 === $value_7); echo $compared_value + $other_value, "\n";
echo '13 8 ', ($value_13 == $value_8 ? '1' : '0') . ($value_13 != $value_8 ? '1' : '0') . ($value_13 === $value_8 ? '1' : '0') . ($value_13 !== $value_8 ? '1' : '0') . ($value_13 < $value_8 ? '1' : '0') . ($value_13 <= $value_8 ? '1' : '0') . ($value_13 > $value_8 ? '1' : '0') . ($value_13 >= $value_8 ? '1' : '0'), ' ';
if ($value_13 < $value_8 || $value_13 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_8 && $value_13 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_8; $other_value = !($value_13 === $value_8); echo $compared_value + $other_value, "\n";
echo '13 9 ', ($value_13 == $value_9 ? '1' : '0') . ($value_13 != $value_9 ? '1' : '0') . ($value_13 === $value_9 ? '1' : '0') . ($value_13 !== $value_9 ? '1' : '0') . ($value_13 < $value_9 ? '1' : '0') . ($value_13 <= $value_9 ? '1' : '0') . ($value_13 > $value_9 ? '1' : '0') . ($value_13 >= $value_9 ? '1' : '0'), ' ';
if ($value_13 < $value_9 || $value_13 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_9 && $value_13 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_9; $other_value = !($value_13 === $value_9); echo $compared_value + $other_value, "\n";
echo '13 10 ', ($value_13 == $value_10 ? '1' : '0') . ($value_13 != $value_10 ? '1' : '0') . ($value_13 === $value_10 ? '1' : '0') . ($value_13 !== $value_10 ? '1' : '0') . ($value_13 < $value_10 ? '1' : '0') . ($value_13 <= $value_10 ? '1' : '0') . ($value_13 > $value_10 ? '1' : '0') . ($value_13 >= $value_10 ? '1' : '0'), ' ';
if ($value_13 < $value_10 || $value_13 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_10 && $value_13 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_10; $other_value = !($value_13 === $value_10); echo $compared_value + $other_value, "\n";
echo '13 11 ', ($value_13 == $value_11 ? '1' : '0') . ($value_13 != $value_11 ? '1' : '0') . ($value_13 === $value_11 ? '1' : '0') . ($value_13 !== $value_11 ? '1' : '0') . ($value_13 < $value_11 ? '1' : '0') . ($value_13 <= $value_11 ? '1' : '0') . ($value_13 > $value_11 ? '1' : '0') . ($value_13 >= $value_11 ? '1' : '0'), ' ';
if ($value_13 < $value_11 || $value_13 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_11 && $value_13 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_11; $other_value = !($value_13 === $value_11); echo $compared_value + $other_value, "\n";
echo '13 12 ', ($value_13 == $value_12 ? '1' : '0') . ($value_13 != $value_12 ? '1' : '0') . ($value_13 === $value_12 ? '1' : '0') . ($value_13 !== $value_12 ? '1' : '0') . ($value_13 < $value_12 ? '1' : '0') . ($value_13 <= $value_12 ? '1' : '0') . ($value_13 > $value_12 ? '1' : '0') . ($value_13 >= $value_12 ? '1' : '0'), ' ';
if ($value_13 < $value_12 || $value_13 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_12 && $value_13 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_12; $other_value = !($value_13 === $value_12); echo $compared_value + $other_value, "\n";
echo '13 13 ', ($value_13 == $value_13 ? '1' : '0') . ($value_13 != $value_13 ? '1' : '0') . ($value_13 === $value_13 ? '1' : '0') . ($value_13 !== $value_13 ? '1' : '0') . ($value_13 < $value_13 ? '1' : '0') . ($value_13 <= $value_13 ? '1' : '0') . ($value_13 > $value_13 ? '1' : '0') . ($value_13 >= $value_13 ? '1' : '0'), ' ';
if ($value_13 < $value_13 || $value_13 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_13 && $value_13 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_13; $other_value = !($value_13 === $value_13); echo $compared_value + $other_value, "\n";
echo '13 14 ', ($value_13 == $value_14 ? '1' : '0') . ($value_13 != $value_14 ? '1' : '0') . ($value_13 === $value_14 ? '1' : '0') . ($value_13 !== $value_14 ? '1' : '0') . ($value_13 < $value_14 ? '1' : '0') . ($value_13 <= $value_14 ? '1' : '0') . ($value_13 > $value_14 ? '1' : '0') . ($value_13 >= $value_14 ? '1' : '0'), ' ';
if ($value_13 < $value_14 || $value_13 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_14 && $value_13 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_14; $other_value = !($value_13 === $value_14); echo $compared_value + $other_value, "\n";
echo '13 15 ', ($value_13 == $value_15 ? '1' : '0') . ($value_13 != $value_15 ? '1' : '0') . ($value_13 === $value_15 ? '1' : '0') . ($value_13 !== $value_15 ? '1' : '0') . ($value_13 < $value_15 ? '1' : '0') . ($value_13 <= $value_15 ? '1' : '0') . ($value_13 > $value_15 ? '1' : '0') . ($value_13 >= $value_15 ? '1' : '0'), ' ';
if ($value_13 < $value_15 || $value_13 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_15 && $value_13 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_15; $other_value = !($value_13 === $value_15); echo $compared_value + $other_value, "\n";
echo '13 16 ', ($value_13 == $value_16 ? '1' : '0') . ($value_13 != $value_16 ? '1' : '0') . ($value_13 === $value_16 ? '1' : '0') . ($value_13 !== $value_16 ? '1' : '0') . ($value_13 < $value_16 ? '1' : '0') . ($value_13 <= $value_16 ? '1' : '0') . ($value_13 > $value_16 ? '1' : '0') . ($value_13 >= $value_16 ? '1' : '0'), ' ';
if ($value_13 < $value_16 || $value_13 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_16 && $value_13 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_16; $other_value = !($value_13 === $value_16); echo $compared_value + $other_value, "\n";
echo '13 17 ', ($value_13 == $value_17 ? '1' : '0') . ($value_13 != $value_17 ? '1' : '0') . ($value_13 === $value_17 ? '1' : '0') . ($value_13 !== $value_17 ? '1' : '0') . ($value_13 < $value_17 ? '1' : '0') . ($value_13 <= $value_17 ? '1' : '0') . ($value_13 > $value_17 ? '1' : '0') . ($value_13 >= $value_17 ? '1' : '0'), ' ';
if ($value_13 < $value_17 || $value_13 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_17 && $value_13 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_17; $other_value = !($value_13 === $value_17); echo $compared_value + $other_value, "\n";
echo '13 18 ', ($value_13 == $value_18 ? '1' : '0') . ($value_13 != $value_18 ? '1' : '0') . ($value_13 === $value_18 ? '1' : '0') . ($value_13 !== $value_18 ? '1' : '0') . ($value_13 < $value_18 ? '1' : '0') . ($value_13 <= $value_18 ? '1' : '0') . ($value_13 > $value_18 ? '1' : '0') . ($value_13 >= $value_18 ? '1' : '0'), ' ';
if ($value_13 < $value_18 || $value_13 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_18 && $value_13 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_18; $other_value = !($value_13 === $value_18); echo $compared_value + $other_value, "\n";
echo '13 19 ', ($value_13 == $value_19 ? '1' : '0') . ($value_13 != $value_19 ? '1' : '0') . ($value_13 === $value_19 ? '1' : '0') . ($value_13 !== $value_19 ? '1' : '0') . ($value_13 < $value_19 ? '1' : '0') . ($value_13 <= $value_19 ? '1' : '0') . ($value_13 > $value_19 ? '1' : '0') . ($value_13 >= $value_19 ? '1' : '0'), ' ';
if ($value_13 < $value_19 || $value_13 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_19 && $value_13 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_19; $other_value = !($value_13 === $value_19); echo $compared_value + $other_value, "\n";
echo '13 20 ', ($value_13 == $value_20 ? '1' : '0') . ($value_13 != $value_20 ? '1' : '0') . ($value_13 === $value_20 ? '1' : '0') . ($value_13 !== $value_20 ? '1' : '0') . ($value_13 < $value_20 ? '1' : '0') . ($value_13 <= $value_20 ? '1' : '0') . ($value_13 > $value_20 ? '1' : '0') . ($value_13 >= $value_20 ? '1' : '0'), ' ';
if ($value_13 < $value_20 || $value_13 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_20 && $value_13 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_20; $other_value = !($value_13 === $value_20); echo $compared_value + $other_value, "\n";
echo '13 21 ', ($value_13 == $value_21 ? '1' : '0') . ($value_13 != $value_21 ? '1' : '0') . ($value_13 === $value_21 ? '1' : '0') . ($value_13 !== $value_21 ? '1' : '0') . ($value_13 < $value_21 ? '1' : '0') . ($value_13 <= $value_21 ? '1' : '0') . ($value_13 > $value_21 ? '1' : '0') . ($value_13 >= $value_21 ? '1' : '0'), ' ';
if ($value_13 < $value_21 || $value_13 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_21 && $value_13 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_21; $other_value = !($value_13 === $value_21); echo $compared_value + $other_value, "\n";
echo '13 22 ', ($value_13 == $value_22 ? '1' : '0') . ($value_13 != $value_22 ? '1' : '0') . ($value_13 === $value_22 ? '1' : '0') . ($value_13 !== $value_22 ? '1' : '0') . ($value_13 < $value_22 ? '1' : '0') . ($value_13 <= $value_22 ? '1' : '0') . ($value_13 > $value_22 ? '1' : '0') . ($value_13 >= $value_22 ? '1' : '0'), ' ';
if ($value_13 < $value_22 || $value_13 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_13 >= $value_22 && $value_13 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_13 <= $value_22; $other_value = !($value_13 === $value_22); echo $compared_value + $other_value, "\n";
echo '14 0 ', ($value_14 == $value_0 ? '1' : '0') . ($value_14 != $value_0 ? '1' : '0') . ($value_14 === $value_0 ? '1' : '0') . ($value_14 !== $value_0 ? '1' : '0') . ($value_14 < $value_0 ? '1' : '0') . ($value_14 <= $value_0 ? '1' : '0') . ($value_14 > $value_0 ? '1' : '0') . ($value_14 >= $value_0 ? '1' : '0'), ' ';
if ($value_14 < $value_0 || $value_14 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_0 && $value_14 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_0; $other_value = !($value_14 === $value_0); echo $compared_value + $other_value, "\n";
echo '14 1 ', ($value_14 == $value_1 ? '1' : '0') . ($value_14 != $value_1 ? '1' : '0') . ($value_14 === $value_1 ? '1' : '0') . ($value_14 !== $value_1 ? '1' : '0') . ($value_14 < $value_1 ? '1' : '0') . ($value_14 <= $value_1 ? '1' : '0') . ($value_14 > $value_1 ? '1' : '0') . ($value_14 >= $value_1 ? '1' : '0'), ' ';
if ($value_14 < $value_1 || $value_14 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_1 && $value_14 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_1; $other_value = !($value_14 === $value_1); echo $compared_value + $other_value, "\n";
echo '14 2 ', ($value_14 == $value_2 ? '1' : '0') . ($value_14 != $value_2 ? '1' : '0') . ($value_14 === $value_2 ? '1' : '0') . ($value_14 !== $value_2 ? '1' : '0') . ($value_14 < $value_2 ? '1' : '0') . ($value_14 <= $value_2 ? '1' : '0') . ($value_14 > $value_2 ? '1' : '0') . ($value_14 >= $value_2 ? '1' : '0'), ' ';
if ($value_14 < $value_2 || $value_14 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_2 && $value_14 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_2; $other_value = !($value_14 === $value_2); echo $compared_value + $other_value, "\n";
echo '14 3 ', ($value_14 == $value_3 ? '1' : '0') . ($value_14 != $value_3 ? '1' : '0') . ($value_14 === $value_3 ? '1' : '0') . ($value_14 !== $value_3 ? '1' : '0') . ($value_14 < $value_3 ? '1' : '0') . ($value_14 <= $value_3 ? '1' : '0') . ($value_14 > $value_3 ? '1' : '0') . ($value_14 >= $value_3 ? '1' : '0'), ' ';
if ($value_14 < $value_3 || $value_14 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_3 && $value_14 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_3; $other_value = !($value_14 === $value_3); echo $compared_value + $other_value, "\n";
echo '14 4 ', ($value_14 == $value_4 ? '1' : '0') . ($value_14 != $value_4 ? '1' : '0') . ($value_14 === $value_4 ? '1' : '0') . ($value_14 !== $value_4 ? '1' : '0') . ($value_14 < $value_4 ? '1' : '0') . ($value_14 <= $value_4 ? '1' : '0') . ($value_14 > $value_4 ? '1' : '0') . ($value_14 >= $value_4 ? '1' : '0'), ' ';
if ($value_14 < $value_4 || $value_14 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_4 && $value_14 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_4; $other_value = !($value_14 === $value_4); echo $compared_value + $other_value, "\n";
echo '14 5 ', ($value_14 == $value_5 ? '1' : '0') . ($value_14 != $value_5 ? '1' : '0') . ($value_14 === $value_5 ? '1' : '0') . ($value_14 !== $value_5 ? '1' : '0') . ($value_14 < $value_5 ? '1' : '0') . ($value_14 <= $value_5 ? '1' : '0') . ($value_14 > $value_5 ? '1' : '0') . ($value_14 >= $value_5 ? '1' : '0'), ' ';
if ($value_14 < $value_5 || $value_14 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_5 && $value_14 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_5; $other_value = !($value_14 === $value_5); echo $compared_value + $other_value, "\n";
echo '14 6 ', ($value_14 == $value_6 ? '1' : '0') . ($value_14 != $value_6 ? '1' : '0') . ($value_14 === $value_6 ? '1' : '0') . ($value_14 !== $value_6 ? '1' : '0') . ($value_14 < $value_6 ? '1' : '0') . ($value_14 <= $value_6 ? '1' : '0') . ($value_14 > $value_6 ? '1' : '0') . ($value_14 >= $value_6 ? '1' : '0'), ' ';
if ($value_14 < $value_6 || $value_14 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_6 && $value_14 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_6; $other_value = !($value_14 === $value_6); echo $compared_value + $other_value, "\n";
echo '14 7 ', ($value_14 == $value_7 ? '1' : '0') . ($value_14 != $value_7 ? '1' : '0') . ($value_14 === $value_7 ? '1' : '0') . ($value_14 !== $value_7 ? '1' : '0') . ($value_14 < $value_7 ? '1' : '0') . ($value_14 <= $value_7 ? '1' : '0') . ($value_14 > $value_7 ? '1' : '0') . ($value_14 >= $value_7 ? '1' : '0'), ' ';
if ($value_14 < $value_7 || $value_14 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_7 && $value_14 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_7; $other_value = !($value_14 === $value_7); echo $compared_value + $other_value, "\n";
echo '14 8 ', ($value_14 == $value_8 ? '1' : '0') . ($value_14 != $value_8 ? '1' : '0') . ($value_14 === $value_8 ? '1' : '0') . ($value_14 !== $value_8 ? '1' : '0') . ($value_14 < $value_8 ? '1' : '0') . ($value_14 <= $value_8 ? '1' : '0') . ($value_14 > $value_8 ? '1' : '0') . ($value_14 >= $value_8 ? '1' : '0'), ' ';
if ($value_14 < $value_8 || $value_14 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_8 && $value_14 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_8; $other_value = !($value_14 === $value_8); echo $compared_value + $other_value, "\n";
echo '14 9 ', ($value_14 == $value_9 ? '1' : '0') . ($value_14 != $value_9 ? '1' : '0') . ($value_14 === $value_9 ? '1' : '0') . ($value_14 !== $value_9 ? '1' : '0') . ($value_14 < $value_9 ? '1' : '0') . ($value_14 <= $value_9 ? '1' : '0') . ($value_14 > $value_9 ? '1' : '0') . ($value_14 >= $value_9 ? '1' : '0'), ' ';
if ($value_14 < $value_9 || $value_14 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_9 && $value_14 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_9; $other_value = !($value_14 === $value_9); echo $compared_value + $other_value, "\n";
echo '14 10 ', ($value_14 == $value_10 ? '1' : '0') . ($value_14 != $value_10 ? '1' : '0') . ($value_14 === $value_10 ? '1' : '0') . ($value_14 !== $value_10 ? '1' : '0') . ($value_14 < $value_10 ? '1' : '0') . ($value_14 <= $value_10 ? '1' : '0') . ($value_14 > $value_10 ? '1' : '0') . ($value_14 >= $value_10 ? '1' : '0'), ' ';
if ($value_14 < $value_10 || $value_14 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_10 && $value_14 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_10; $other_value = !($value_14 === $value_10); echo $compared_value + $other_value, "\n";
echo '14 11 ', ($value_14 == $value_11 ? '1' : '0') . ($value_14 != $value_11 ? '1' : '0') . ($value_14 === $value_11 ? '1' : '0') . ($value_14 !== $value_11 ? '1' : '0') . ($value_14 < $value_11 ? '1' : '0') . ($value_14 <= $value_11 ? '1' : '0') . ($value_14 > $value_11 ? '1' : '0') . ($value_14 >= $value_11 ? '1' : '0'), ' ';
if ($value_14 < $value_11 || $value_14 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_11 && $value_14 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_11; $other_value = !($value_14 === $value_11); echo $compared_value + $other_value, "\n";
echo '14 12 ', ($value_14 == $value_12 ? '1' : '0') . ($value_14 != $value_12 ? '1' : '0') . ($value_14 === $value_12 ? '1' : '0') . ($value_14 !== $value_12 ? '1' : '0') . ($value_14 < $value_12 ? '1' : '0') . ($value_14 <= $value_12 ? '1' : '0') . ($value_14 > $value_12 ? '1' : '0') . ($value_14 >= $value_12 ? '1' : '0'), ' ';
if ($value_14 < $value_12 || $value_14 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_12 && $value_14 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_12; $other_value = !($value_14 === $value_12); echo $compared_value + $other_value, "\n";
echo '14 13 ', ($value_14 == $value_13 ? '1' : '0') . ($value_14 != $value_13 ? '1' : '0') . ($value_14 === $value_13 ? '1' : '0') . ($value_14 !== $value_13 ? '1' : '0') . ($value_14 < $value_13 ? '1' : '0') . ($value_14 <= $value_13 ? '1' : '0') . ($value_14 > $value_13 ? '1' : '0') . ($value_14 >= $value_13 ? '1' : '0'), ' ';
if ($value_14 < $value_13 || $value_14 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_13 && $value_14 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_13; $other_value = !($value_14 === $value_13); echo $compared_value + $other_value, "\n";
echo '14 14 ', ($value_14 == $value_14 ? '1' : '0') . ($value_14 != $value_14 ? '1' : '0') . ($value_14 === $value_14 ? '1' : '0') . ($value_14 !== $value_14 ? '1' : '0') . ($value_14 < $value_14 ? '1' : '0') . ($value_14 <= $value_14 ? '1' : '0') . ($value_14 > $value_14 ? '1' : '0') . ($value_14 >= $value_14 ? '1' : '0'), ' ';
if ($value_14 < $value_14 || $value_14 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_14 && $value_14 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_14; $other_value = !($value_14 === $value_14); echo $compared_value + $other_value, "\n";
echo '14 15 ', ($value_14 == $value_15 ? '1' : '0') . ($value_14 != $value_15 ? '1' : '0') . ($value_14 === $value_15 ? '1' : '0') . ($value_14 !== $value_15 ? '1' : '0') . ($value_14 < $value_15 ? '1' : '0') . ($value_14 <= $value_15 ? '1' : '0') . ($value_14 > $value_15 ? '1' : '0') . ($value_14 >= $value_15 ? '1' : '0'), ' ';
if ($value_14 < $value_15 || $value_14 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_15 && $value_14 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_15; $other_value = !($value_14 === $value_15); echo $compared_value + $other_value, "\n";
echo '14 16 ', ($value_14 == $value_16 ? '1' : '0') . ($value_14 != $value_16 ? '1' : '0') . ($value_14 === $value_16 ? '1' : '0') . ($value_14 !== $value_16 ? '1' : '0') . ($value_14 < $value_16 ? '1' : '0') . ($value_14 <= $value_16 ? '1' : '0') . ($value_14 > $value_16 ? '1' : '0') . ($value_14 >= $value_16 ? '1' : '0'), ' ';
if ($value_14 < $value_16 || $value_14 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_16 && $value_14 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_16; $other_value = !($value_14 === $value_16); echo $compared_value + $other_value, "\n";
echo '14 17 ', ($value_14 == $value_17 ? '1' : '0') . ($value_14 != $value_17 ? '1' : '0') . ($value_14 === $value_17 ? '1' : '0') . ($value_14 !== $value_17 ? '1' : '0') . ($value_14 < $value_17 ? '1' : '0') . ($value_14 <= $value_17 ? '1' : '0') . ($value_14 > $value_17 ? '1' : '0') . ($value_14 >= $value_17 ? '1' : '0'), ' ';
if ($value_14 < $value_17 || $value_14 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_17 && $value_14 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_17; $other_value = !($value_14 === $value_17); echo $compared_value + $other_value, "\n";
echo '14 18 ', ($value_14 == $value_18 ? '1' : '0') . ($value_14 != $value_18 ? '1' : '0') . ($value_14 === $value_18 ? '1' : '0') . ($value_14 !== $value_18 ? '1' : '0') . ($value_14 < $value_18 ? '1' : '0') . ($value_14 <= $value_18 ? '1' : '0') . ($value_14 > $value_18 ? '1' : '0') . ($value_14 >= $value_18 ? '1' : '0'), ' ';
if ($value_14 < $value_18 || $value_14 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_18 && $value_14 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_18; $other_value = !($value_14 === $value_18); echo $compared_value + $other_value, "\n";
echo '14 19 ', ($value_14 == $value_19 ? '1' : '0') . ($value_14 != $value_19 ? '1' : '0') . ($value_14 === $value_19 ? '1' : '0') . ($value_14 !== $value_19 ? '1' : '0') . ($value_14 < $value_19 ? '1' : '0') . ($value_14 <= $value_19 ? '1' : '0') . ($value_14 > $value_19 ? '1' : '0') . ($value_14 >= $value_19 ? '1' : '0'), ' ';
if ($value_14 < $value_19 || $value_14 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_19 && $value_14 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_19; $other_value = !($value_14 === $value_19); echo $compared_value + $other_value, "\n";
echo '14 20 ', ($value_14 == $value_20 ? '1' : '0') . ($value_14 != $value_20 ? '1' : '0') . ($value_14 === $value_20 ? '1' : '0') . ($value_14 !== $value_20 ? '1' : '0') . ($value_14 < $value_20 ? '1' : '0') . ($value_14 <= $value_20 ? '1' : '0') . ($value_14 > $value_20 ? '1' : '0') . ($value_14 >= $value_20 ? '1' : '0'), ' ';
if ($value_14 < $value_20 || $value_14 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_20 && $value_14 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_20; $other_value = !($value_14 === $value_20); echo $compared_value + $other_value, "\n";
echo '14 21 ', ($value_14 == $value_21 ? '1' : '0') . ($value_14 != $value_21 ? '1' : '0') . ($value_14 === $value_21 ? '1' : '0') . ($value_14 !== $value_21 ? '1' : '0') . ($value_14 < $value_21 ? '1' : '0') . ($value_14 <= $value_21 ? '1' : '0') . ($value_14 > $value_21 ? '1' : '0') . ($value_14 >= $value_21 ? '1' : '0'), ' ';
if ($value_14 < $value_21 || $value_14 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_21 && $value_14 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_21; $other_value = !($value_14 === $value_21); echo $compared_value + $other_value, "\n";
echo '14 22 ', ($value_14 == $value_22 ? '1' : '0') . ($value_14 != $value_22 ? '1' : '0') . ($value_14 === $value_22 ? '1' : '0') . ($value_14 !== $value_22 ? '1' : '0') . ($value_14 < $value_22 ? '1' : '0') . ($value_14 <= $value_22 ? '1' : '0') . ($value_14 > $value_22 ? '1' : '0') . ($value_14 >= $value_22 ? '1' : '0'), ' ';
if ($value_14 < $value_22 || $value_14 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_14 >= $value_22 && $value_14 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_14 <= $value_22; $other_value = !($value_14 === $value_22); echo $compared_value + $other_value, "\n";
echo '15 0 ', ($value_15 == $value_0 ? '1' : '0') . ($value_15 != $value_0 ? '1' : '0') . ($value_15 === $value_0 ? '1' : '0') . ($value_15 !== $value_0 ? '1' : '0') . ($value_15 < $value_0 ? '1' : '0') . ($value_15 <= $value_0 ? '1' : '0') . ($value_15 > $value_0 ? '1' : '0') . ($value_15 >= $value_0 ? '1' : '0'), ' ';
if ($value_15 < $value_0 || $value_15 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_0 && $value_15 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_0; $other_value = !($value_15 === $value_0); echo $compared_value + $other_value, "\n";
echo '15 1 ', ($value_15 == $value_1 ? '1' : '0') . ($value_15 != $value_1 ? '1' : '0') . ($value_15 === $value_1 ? '1' : '0') . ($value_15 !== $value_1 ? '1' : '0') . ($value_15 < $value_1 ? '1' : '0') . ($value_15 <= $value_1 ? '1' : '0') . ($value_15 > $value_1 ? '1' : '0') . ($value_15 >= $value_1 ? '1' : '0'), ' ';
if ($value_15 < $value_1 || $value_15 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_1 && $value_15 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_1; $other_value = !($value_15 === $value_1); echo $compared_value + $other_value, "\n";
echo '15 2 ', ($value_15 == $value_2 ? '1' : '0') . ($value_15 != $value_2 ? '1' : '0') . ($value_15 === $value_2 ? '1' : '0') . ($value_15 !== $value_2 ? '1' : '0') . ($value_15 < $value_2 ? '1' : '0') . ($value_15 <= $value_2 ? '1' : '0') . ($value_15 > $value_2 ? '1' : '0') . ($value_15 >= $value_2 ? '1' : '0'), ' ';
if ($value_15 < $value_2 || $value_15 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_2 && $value_15 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_2; $other_value = !($value_15 === $value_2); echo $compared_value + $other_value, "\n";
echo '15 3 ', ($value_15 == $value_3 ? '1' : '0') . ($value_15 != $value_3 ? '1' : '0') . ($value_15 === $value_3 ? '1' : '0') . ($value_15 !== $value_3 ? '1' : '0') . ($value_15 < $value_3 ? '1' : '0') . ($value_15 <= $value_3 ? '1' : '0') . ($value_15 > $value_3 ? '1' : '0') . ($value_15 >= $value_3 ? '1' : '0'), ' ';
if ($value_15 < $value_3 || $value_15 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_3 && $value_15 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_3; $other_value = !($value_15 === $value_3); echo $compared_value + $other_value, "\n";
echo '15 4 ', ($value_15 == $value_4 ? '1' : '0') . ($value_15 != $value_4 ? '1' : '0') . ($value_15 === $value_4 ? '1' : '0') . ($value_15 !== $value_4 ? '1' : '0') . ($value_15 < $value_4 ? '1' : '0') . ($value_15 <= $value_4 ? '1' : '0') . ($value_15 > $value_4 ? '1' : '0') . ($value_15 >= $value_4 ? '1' : '0'), ' ';
if ($value_15 < $value_4 || $value_15 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_4 && $value_15 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_4; $other_value = !($value_15 === $value_4); echo $compared_value + $other_value, "\n";
echo '15 5 ', ($value_15 == $value_5 ? '1' : '0') . ($value_15 != $value_5 ? '1' : '0') . ($value_15 === $value_5 ? '1' : '0') . ($value_15 !== $value_5 ? '1' : '0') . ($value_15 < $value_5 ? '1' : '0') . ($value_15 <= $value_5 ? '1' : '0') . ($value_15 > $value_5 ? '1' : '0') . ($value_15 >= $value_5 ? '1' : '0'), ' ';
if ($value_15 < $value_5 || $value_15 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_5 && $value_15 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_5; $other_value = !($value_15 === $value_5); echo $compared_value + $other_value, "\n";
echo '15 6 ', ($value_15 == $value_6 ? '1' : '0') . ($value_15 != $value_6 ? '1' : '0') . ($value_15 === $value_6 ? '1' : '0') . ($value_15 !== $value_6 ? '1' : '0') . ($value_15 < $value_6 ? '1' : '0') . ($value_15 <= $value_6 ? '1' : '0') . ($value_15 > $value_6 ? '1' : '0') . ($value_15 >= $value_6 ? '1' : '0'), ' ';
if ($value_15 < $value_6 || $value_15 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_6 && $value_15 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_6; $other_value = !($value_15 === $value_6); echo $compared_value + $other_value, "\n";
echo '15 7 ', ($value_15 == $value_7 ? '1' : '0') . ($value_15 != $value_7 ? '1' : '0') . ($value_15 === $value_7 ? '1' : '0') . ($value_15 !== $value_7 ? '1' : '0') . ($value_15 < $value_7 ? '1' : '0') . ($value_15 <= $value_7 ? '1' : '0') . ($value_15 > $value_7 ? '1' : '0') . ($value_15 >= $value_7 ? '1' : '0'), ' ';
if ($value_15 < $value_7 || $value_15 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_7 && $value_15 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_7; $other_value = !($value_15 === $value_7); echo $compared_value + $other_value, "\n";
echo '15 8 ', ($value_15 == $value_8 ? '1' : '0') . ($value_15 != $value_8 ? '1' : '0') . ($value_15 === $value_8 ? '1' : '0') . ($value_15 !== $value_8 ? '1' : '0') . ($value_15 < $value_8 ? '1' : '0') . ($value_15 <= $value_8 ? '1' : '0') . ($value_15 > $value_8 ? '1' : '0') . ($value_15 >= $value_8 ? '1' : '0'), ' ';
if ($value_15 < $value_8 || $value_15 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_8 && $value_15 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_8; $other_value = !($value_15 === $value_8); echo $compared_value + $other_value, "\n";
echo '15 9 ', ($value_15 == $value_9 ? '1' : '0') . ($value_15 != $value_9 ? '1' : '0') . ($value_15 === $value_9 ? '1' : '0') . ($value_15 !== $value_9 ? '1' : '0') . ($value_15 < $value_9 ? '1' : '0') . ($value_15 <= $value_9 ? '1' : '0') . ($value_15 > $value_9 ? '1' : '0') . ($value_15 >= $value_9 ? '1' : '0'), ' ';
if ($value_15 < $value_9 || $value_15 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_9 && $value_15 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_9; $other_value = !($value_15 === $value_9); echo $compared_value + $other_value, "\n";
echo '15 10 ', ($value_15 == $value_10 ? '1' : '0') . ($value_15 != $value_10 ? '1' : '0') . ($value_15 === $value_10 ? '1' : '0') . ($value_15 !== $value_10 ? '1' : '0') . ($value_15 < $value_10 ? '1' : '0') . ($value_15 <= $value_10 ? '1' : '0') . ($value_15 > $value_10 ? '1' : '0') . ($value_15 >= $value_10 ? '1' : '0'), ' ';
if ($value_15 < $value_10 || $value_15 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_10 && $value_15 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_10; $other_value = !($value_15 === $value_10); echo $compared_value + $other_value, "\n";
echo '15 11 ', ($value_15 == $value_11 ? '1' : '0') . ($value_15 != $value_11 ? '1' : '0') . ($value_15 === $value_11 ? '1' : '0') . ($value_15 !== $value_11 ? '1' : '0') . ($value_15 < $value_11 ? '1' : '0') . ($value_15 <= $value_11 ? '1' : '0') . ($value_15 > $value_11 ? '1' : '0') . ($value_15 >= $value_11 ? '1' : '0'), ' ';
if ($value_15 < $value_11 || $value_15 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_11 && $value_15 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_11; $other_value = !($value_15 === $value_11); echo $compared_value + $other_value, "\n";
echo '15 12 ', ($value_15 == $value_12 ? '1' : '0') . ($value_15 != $value_12 ? '1' : '0') . ($value_15 === $value_12 ? '1' : '0') . ($value_15 !== $value_12 ? '1' : '0') . ($value_15 < $value_12 ? '1' : '0') . ($value_15 <= $value_12 ? '1' : '0') . ($value_15 > $value_12 ? '1' : '0') . ($value_15 >= $value_12 ? '1' : '0'), ' ';
if ($value_15 < $value_12 || $value_15 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_12 && $value_15 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_12; $other_value = !($value_15 === $value_12); echo $compared_value + $other_value, "\n";
echo '15 13 ', ($value_15 == $value_13 ? '1' : '0') . ($value_15 != $value_13 ? '1' : '0') . ($value_15 === $value_13 ? '1' : '0') . ($value_15 !== $value_13 ? '1' : '0') . ($value_15 < $value_13 ? '1' : '0') . ($value_15 <= $value_13 ? '1' : '0') . ($value_15 > $value_13 ? '1' : '0') . ($value_15 >= $value_13 ? '1' : '0'), ' ';
if ($value_15 < $value_13 || $value_15 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_13 && $value_15 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_13; $other_value = !($value_15 === $value_13); echo $compared_value + $other_value, "\n";
echo '15 14 ', ($value_15 == $value_14 ? '1' : '0') . ($value_15 != $value_14 ? '1' : '0') . ($value_15 === $value_14 ? '1' : '0') . ($value_15 !== $value_14 ? '1' : '0') . ($value_15 < $value_14 ? '1' : '0') . ($value_15 <= $value_14 ? '1' : '0') . ($value_15 > $value_14 ? '1' : '0') . ($value_15 >= $value_14 ? '1' : '0'), ' ';
if ($value_15 < $value_14 || $value_15 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_14 && $value_15 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_14; $other_value = !($value_15 === $value_14); echo $compared_value + $other_value, "\n";
echo '15 15 ', ($value_15 == $value_15 ? '1' : '0') . ($value_15 != $value_15 ? '1' : '0') . ($value_15 === $value_15 ? '1' : '0') . ($value_15 !== $value_15 ? '1' : '0') . ($value_15 < $value_15 ? '1' : '0') . ($value_15 <= $value_15 ? '1' : '0') . ($value_15 > $value_15 ? '1' : '0') . ($value_15 >= $value_15 ? '1' : '0'), ' ';
if ($value_15 < $value_15 || $value_15 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_15 && $value_15 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_15; $other_value = !($value_15 === $value_15); echo $compared_value + $other_value, "\n";
echo '15 16 ', ($value_15 == $value_16 ? '1' : '0') . ($value_15 != $value_16 ? '1' : '0') . ($value_15 === $value_16 ? '1' : '0') . ($value_15 !== $value_16 ? '1' : '0') . ($value_15 < $value_16 ? '1' : '0') . ($value_15 <= $value_16 ? '1' : '0') . ($value_15 > $value_16 ? '1' : '0') . ($value_15 >= $value_16 ? '1' : '0'), ' ';
if ($value_15 < $value_16 || $value_15 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_16 && $value_15 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_16; $other_value = !($value_15 === $value_16); echo $compared_value + $other_value, "\n";
echo '15 17 ', ($value_15 == $value_17 ? '1' : '0') . ($value_15 != $value_17 ? '1' : '0') . ($value_15 === $value_17 ? '1' : '0') . ($value_15 !== $value_17 ? '1' : '0') . ($value_15 < $value_17 ? '1' : '0') . ($value_15 <= $value_17 ? '1' : '0') . ($value_15 > $value_17 ? '1' : '0') . ($value_15 >= $value_17 ? '1' : '0'), ' ';
if ($value_15 < $value_17 || $value_15 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_17 && $value_15 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_17; $other_value = !($value_15 === $value_17); echo $compared_value + $other_value, "\n";
echo '15 18 ', ($value_15 == $value_18 ? '1' : '0') . ($value_15 != $value_18 ? '1' : '0') . ($value_15 === $value_18 ? '1' : '0') . ($value_15 !== $value_18 ? '1' : '0') . ($value_15 < $value_18 ? '1' : '0') . ($value_15 <= $value_18 ? '1' : '0') . ($value_15 > $value_18 ? '1' : '0') . ($value_15 >= $value_18 ? '1' : '0'), ' ';
if ($value_15 < $value_18 || $value_15 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_18 && $value_15 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_18; $other_value = !($value_15 === $value_18); echo $compared_value + $other_value, "\n";
echo '15 19 ', ($value_15 == $value_19 ? '1' : '0') . ($value_15 != $value_19 ? '1' : '0') . ($value_15 === $value_19 ? '1' : '0') . ($value_15 !== $value_19 ? '1' : '0') . ($value_15 < $value_19 ? '1' : '0') . ($value_15 <= $value_19 ? '1' : '0') . ($value_15 > $value_19 ? '1' : '0') . ($value_15 >= $value_19 ? '1' : '0'), ' ';
if ($value_15 < $value_19 || $value_15 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_19 && $value_15 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_19; $other_value = !($value_15 === $value_19); echo $compared_value + $other_value, "\n";
echo '15 20 ', ($value_15 == $value_20 ? '1' : '0') . ($value_15 != $value_20 ? '1' : '0') . ($value_15 === $value_20 ? '1' : '0') . ($value_15 !== $value_20 ? '1' : '0') . ($value_15 < $value_20 ? '1' : '0') . ($value_15 <= $value_20 ? '1' : '0') . ($value_15 > $value_20 ? '1' : '0') . ($value_15 >= $value_20 ? '1' : '0'), ' ';
if ($value_15 < $value_20 || $value_15 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_20 && $value_15 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_20; $other_value = !($value_15 === $value_20); echo $compared_value + $other_value, "\n";
echo '15 21 ', ($value_15 == $value_21 ? '1' : '0') . ($value_15 != $value_21 ? '1' : '0') . ($value_15 === $value_21 ? '1' : '0') . ($value_15 !== $value_21 ? '1' : '0') . ($value_15 < $value_21 ? '1' : '0') . ($value_15 <= $value_21 ? '1' : '0') . ($value_15 > $value_21 ? '1' : '0') . ($value_15 >= $value_21 ? '1' : '0'), ' ';
if ($value_15 < $value_21 || $value_15 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_21 && $value_15 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_21; $other_value = !($value_15 === $value_21); echo $compared_value + $other_value, "\n";
echo '15 22 ', ($value_15 == $value_22 ? '1' : '0') . ($value_15 != $value_22 ? '1' : '0') . ($value_15 === $value_22 ? '1' : '0') . ($value_15 !== $value_22 ? '1' : '0') . ($value_15 < $value_22 ? '1' : '0') . ($value_15 <= $value_22 ? '1' : '0') . ($value_15 > $value_22 ? '1' : '0') . ($value_15 >= $value_22 ? '1' : '0'), ' ';
if ($value_15 < $value_22 || $value_15 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_15 >= $value_22 && $value_15 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_15 <= $value_22; $other_value = !($value_15 === $value_22); echo $compared_value + $other_value, "\n";
echo '16 0 ', ($value_16 == $value_0 ? '1' : '0') . ($value_16 != $value_0 ? '1' : '0') . ($value_16 === $value_0 ? '1' : '0') . ($value_16 !== $value_0 ? '1' : '0') . ($value_16 < $value_0 ? '1' : '0') . ($value_16 <= $value_0 ? '1' : '0') . ($value_16 > $value_0 ? '1' : '0') . ($value_16 >= $value_0 ? '1' : '0'), ' ';
if ($value_16 < $value_0 || $value_16 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_0 && $value_16 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_0; $other_value = !($value_16 === $value_0); echo $compared_value + $other_value, "\n";
echo '16 1 ', ($value_16 == $value_1 ? '1' : '0') . ($value_16 != $value_1 ? '1' : '0') . ($value_16 === $value_1 ? '1' : '0') . ($value_16 !== $value_1 ? '1' : '0') . ($value_16 < $value_1 ? '1' : '0') . ($value_16 <= $value_1 ? '1' : '0') . ($value_16 > $value_1 ? '1' : '0') . ($value_16 >= $value_1 ? '1' : '0'), ' ';
if ($value_16 < $value_1 || $value_16 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_1 && $value_16 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_1; $other_value = !($value_16 === $value_1); echo $compared_value + $other_value, "\n";
echo '16 2 ', ($value_16 == $value_2 ? '1' : '0') . ($value_16 != $value_2 ? '1' : '0') . ($value_16 === $value_2 ? '1' : '0') . ($value_16 !== $value_2 ? '1' : '0') . ($value_16 < $value_2 ? '1' : '0') . ($value_16 <= $value_2 ? '1' : '0') . ($value_16 > $value_2 ? '1' : '0') . ($value_16 >= $value_2 ? '1' : '0'), ' ';
if ($value_16 < $value_2 || $value_16 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_2 && $value_16 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_2; $other_value = !($value_16 === $value_2); echo $compared_value + $other_value, "\n";
echo '16 3 ', ($value_16 == $value_3 ? '1' : '0') . ($value_16 != $value_3 ? '1' : '0') . ($value_16 === $value_3 ? '1' : '0') . ($value_16 !== $value_3 ? '1' : '0') . ($value_16 < $value_3 ? '1' : '0') . ($value_16 <= $value_3 ? '1' : '0') . ($value_16 > $value_3 ? '1' : '0') . ($value_16 >= $value_3 ? '1' : '0'), ' ';
if ($value_16 < $value_3 || $value_16 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_3 && $value_16 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_3; $other_value = !($value_16 === $value_3); echo $compared_value + $other_value, "\n";
echo '16 4 ', ($value_16 == $value_4 ? '1' : '0') . ($value_16 != $value_4 ? '1' : '0') . ($value_16 === $value_4 ? '1' : '0') . ($value_16 !== $value_4 ? '1' : '0') . ($value_16 < $value_4 ? '1' : '0') . ($value_16 <= $value_4 ? '1' : '0') . ($value_16 > $value_4 ? '1' : '0') . ($value_16 >= $value_4 ? '1' : '0'), ' ';
if ($value_16 < $value_4 || $value_16 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_4 && $value_16 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_4; $other_value = !($value_16 === $value_4); echo $compared_value + $other_value, "\n";
echo '16 5 ', ($value_16 == $value_5 ? '1' : '0') . ($value_16 != $value_5 ? '1' : '0') . ($value_16 === $value_5 ? '1' : '0') . ($value_16 !== $value_5 ? '1' : '0') . ($value_16 < $value_5 ? '1' : '0') . ($value_16 <= $value_5 ? '1' : '0') . ($value_16 > $value_5 ? '1' : '0') . ($value_16 >= $value_5 ? '1' : '0'), ' ';
if ($value_16 < $value_5 || $value_16 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_5 && $value_16 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_5; $other_value = !($value_16 === $value_5); echo $compared_value + $other_value, "\n";
echo '16 6 ', ($value_16 == $value_6 ? '1' : '0') . ($value_16 != $value_6 ? '1' : '0') . ($value_16 === $value_6 ? '1' : '0') . ($value_16 !== $value_6 ? '1' : '0') . ($value_16 < $value_6 ? '1' : '0') . ($value_16 <= $value_6 ? '1' : '0') . ($value_16 > $value_6 ? '1' : '0') . ($value_16 >= $value_6 ? '1' : '0'), ' ';
if ($value_16 < $value_6 || $value_16 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_6 && $value_16 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_6; $other_value = !($value_16 === $value_6); echo $compared_value + $other_value, "\n";
echo '16 7 ', ($value_16 == $value_7 ? '1' : '0') . ($value_16 != $value_7 ? '1' : '0') . ($value_16 === $value_7 ? '1' : '0') . ($value_16 !== $value_7 ? '1' : '0') . ($value_16 < $value_7 ? '1' : '0') . ($value_16 <= $value_7 ? '1' : '0') . ($value_16 > $value_7 ? '1' : '0') . ($value_16 >= $value_7 ? '1' : '0'), ' ';
if ($value_16 < $value_7 || $value_16 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_7 && $value_16 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_7; $other_value = !($value_16 === $value_7); echo $compared_value + $other_value, "\n";
echo '16 8 ', ($value_16 == $value_8 ? '1' : '0') . ($value_16 != $value_8 ? '1' : '0') . ($value_16 === $value_8 ? '1' : '0') . ($value_16 !== $value_8 ? '1' : '0') . ($value_16 < $value_8 ? '1' : '0') . ($value_16 <= $value_8 ? '1' : '0') . ($value_16 > $value_8 ? '1' : '0') . ($value_16 >= $value_8 ? '1' : '0'), ' ';
if ($value_16 < $value_8 || $value_16 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_8 && $value_16 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_8; $other_value = !($value_16 === $value_8); echo $compared_value + $other_value, "\n";
echo '16 9 ', ($value_16 == $value_9 ? '1' : '0') . ($value_16 != $value_9 ? '1' : '0') . ($value_16 === $value_9 ? '1' : '0') . ($value_16 !== $value_9 ? '1' : '0') . ($value_16 < $value_9 ? '1' : '0') . ($value_16 <= $value_9 ? '1' : '0') . ($value_16 > $value_9 ? '1' : '0') . ($value_16 >= $value_9 ? '1' : '0'), ' ';
if ($value_16 < $value_9 || $value_16 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_9 && $value_16 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_9; $other_value = !($value_16 === $value_9); echo $compared_value + $other_value, "\n";
echo '16 10 ', ($value_16 == $value_10 ? '1' : '0') . ($value_16 != $value_10 ? '1' : '0') . ($value_16 === $value_10 ? '1' : '0') . ($value_16 !== $value_10 ? '1' : '0') . ($value_16 < $value_10 ? '1' : '0') . ($value_16 <= $value_10 ? '1' : '0') . ($value_16 > $value_10 ? '1' : '0') . ($value_16 >= $value_10 ? '1' : '0'), ' ';
if ($value_16 < $value_10 || $value_16 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_10 && $value_16 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_10; $other_value = !($value_16 === $value_10); echo $compared_value + $other_value, "\n";
echo '16 11 ', ($value_16 == $value_11 ? '1' : '0') . ($value_16 != $value_11 ? '1' : '0') . ($value_16 === $value_11 ? '1' : '0') . ($value_16 !== $value_11 ? '1' : '0') . ($value_16 < $value_11 ? '1' : '0') . ($value_16 <= $value_11 ? '1' : '0') . ($value_16 > $value_11 ? '1' : '0') . ($value_16 >= $value_11 ? '1' : '0'), ' ';
if ($value_16 < $value_11 || $value_16 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_11 && $value_16 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_11; $other_value = !($value_16 === $value_11); echo $compared_value + $other_value, "\n";
echo '16 12 ', ($value_16 == $value_12 ? '1' : '0') . ($value_16 != $value_12 ? '1' : '0') . ($value_16 === $value_12 ? '1' : '0') . ($value_16 !== $value_12 ? '1' : '0') . ($value_16 < $value_12 ? '1' : '0') . ($value_16 <= $value_12 ? '1' : '0') . ($value_16 > $value_12 ? '1' : '0') . ($value_16 >= $value_12 ? '1' : '0'), ' ';
if ($value_16 < $value_12 || $value_16 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_12 && $value_16 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_12; $other_value = !($value_16 === $value_12); echo $compared_value + $other_value, "\n";
echo '16 13 ', ($value_16 == $value_13 ? '1' : '0') . ($value_16 != $value_13 ? '1' : '0') . ($value_16 === $value_13 ? '1' : '0') . ($value_16 !== $value_13 ? '1' : '0') . ($value_16 < $value_13 ? '1' : '0') . ($value_16 <= $value_13 ? '1' : '0') . ($value_16 > $value_13 ? '1' : '0') . ($value_16 >= $value_13 ? '1' : '0'), ' ';
if ($value_16 < $value_13 || $value_16 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_13 && $value_16 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_13; $other_value = !($value_16 === $value_13); echo $compared_value + $other_value, "\n";
echo '16 14 ', ($value_16 == $value_14 ? '1' : '0') . ($value_16 != $value_14 ? '1' : '0') . ($value_16 === $value_14 ? '1' : '0') . ($value_16 !== $value_14 ? '1' : '0') . ($value_16 < $value_14 ? '1' : '0') . ($value_16 <= $value_14 ? '1' : '0') . ($value_16 > $value_14 ? '1' : '0') . ($value_16 >= $value_14 ? '1' : '0'), ' ';
if ($value_16 < $value_14 || $value_16 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_14 && $value_16 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_14; $other_value = !($value_16 === $value_14); echo $compared_value + $other_value, "\n";
echo '16 15 ', ($value_16 == $value_15 ? '1' : '0') . ($value_16 != $value_15 ? '1' : '0') . ($value_16 === $value_15 ? '1' : '0') . ($value_16 !== $value_15 ? '1' : '0') . ($value_16 < $value_15 ? '1' : '0') . ($value_16 <= $value_15 ? '1' : '0') . ($value_16 > $value_15 ? '1' : '0') . ($value_16 >= $value_15 ? '1' : '0'), ' ';
if ($value_16 < $value_15 || $value_16 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_15 && $value_16 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_15; $other_value = !($value_16 === $value_15); echo $compared_value + $other_value, "\n";
echo '16 16 ', ($value_16 == $value_16 ? '1' : '0') . ($value_16 != $value_16 ? '1' : '0') . ($value_16 === $value_16 ? '1' : '0') . ($value_16 !== $value_16 ? '1' : '0') . ($value_16 < $value_16 ? '1' : '0') . ($value_16 <= $value_16 ? '1' : '0') . ($value_16 > $value_16 ? '1' : '0') . ($value_16 >= $value_16 ? '1' : '0'), ' ';
if ($value_16 < $value_16 || $value_16 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_16 && $value_16 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_16; $other_value = !($value_16 === $value_16); echo $compared_value + $other_value, "\n";
echo '16 17 ', ($value_16 == $value_17 ? '1' : '0') . ($value_16 != $value_17 ? '1' : '0') . ($value_16 === $value_17 ? '1' : '0') . ($value_16 !== $value_17 ? '1' : '0') . ($value_16 < $value_17 ? '1' : '0') . ($value_16 <= $value_17 ? '1' : '0') . ($value_16 > $value_17 ? '1' : '0') . ($value_16 >= $value_17 ? '1' : '0'), ' ';
if ($value_16 < $value_17 || $value_16 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_17 && $value_16 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_17; $other_value = !($value_16 === $value_17); echo $compared_value + $other_value, "\n";
echo '16 18 ', ($value_16 == $value_18 ? '1' : '0') . ($value_16 != $value_18 ? '1' : '0') . ($value_16 === $value_18 ? '1' : '0') . ($value_16 !== $value_18 ? '1' : '0') . ($value_16 < $value_18 ? '1' : '0') . ($value_16 <= $value_18 ? '1' : '0') . ($value_16 > $value_18 ? '1' : '0') . ($value_16 >= $value_18 ? '1' : '0'), ' ';
if ($value_16 < $value_18 || $value_16 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_18 && $value_16 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_18; $other_value = !($value_16 === $value_18); echo $compared_value + $other_value, "\n";
echo '16 19 ', ($value_16 == $value_19 ? '1' : '0') . ($value_16 != $value_19 ? '1' : '0') . ($value_16 === $value_19 ? '1' : '0') . ($value_16 !== $value_19 ? '1' : '0') . ($value_16 < $value_19 ? '1' : '0') . ($value_16 <= $value_19 ? '1' : '0') . ($value_16 > $value_19 ? '1' : '0') . ($value_16 >= $value_19 ? '1' : '0'), ' ';
if ($value_16 < $value_19 || $value_16 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_19 && $value_16 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_19; $other_value = !($value_16 === $value_19); echo $compared_value + $other_value, "\n";
echo '16 20 ', ($value_16 == $value_20 ? '1' : '0') . ($value_16 != $value_20 ? '1' : '0') . ($value_16 === $value_20 ? '1' : '0') . ($value_16 !== $value_20 ? '1' : '0') . ($value_16 < $value_20 ? '1' : '0') . ($value_16 <= $value_20 ? '1' : '0') . ($value_16 > $value_20 ? '1' : '0') . ($value_16 >= $value_20 ? '1' : '0'), ' ';
if ($value_16 < $value_20 || $value_16 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_20 && $value_16 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_20; $other_value = !($value_16 === $value_20); echo $compared_value + $other_value, "\n";
echo '16 21 ', ($value_16 == $value_21 ? '1' : '0') . ($value_16 != $value_21 ? '1' : '0') . ($value_16 === $value_21 ? '1' : '0') . ($value_16 !== $value_21 ? '1' : '0') . ($value_16 < $value_21 ? '1' : '0') . ($value_16 <= $value_21 ? '1' : '0') . ($value_16 > $value_21 ? '1' : '0') . ($value_16 >= $value_21 ? '1' : '0'), ' ';
if ($value_16 < $value_21 || $value_16 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_21 && $value_16 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_21; $other_value = !($value_16 === $value_21); echo $compared_value + $other_value, "\n";
echo '16 22 ', ($value_16 == $value_22 ? '1' : '0') . ($value_16 != $value_22 ? '1' : '0') . ($value_16 === $value_22 ? '1' : '0') . ($value_16 !== $value_22 ? '1' : '0') . ($value_16 < $value_22 ? '1' : '0') . ($value_16 <= $value_22 ? '1' : '0') . ($value_16 > $value_22 ? '1' : '0') . ($value_16 >= $value_22 ? '1' : '0'), ' ';
if ($value_16 < $value_22 || $value_16 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_16 >= $value_22 && $value_16 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_16 <= $value_22; $other_value = !($value_16 === $value_22); echo $compared_value + $other_value, "\n";
echo '17 0 ', ($value_17 == $value_0 ? '1' : '0') . ($value_17 != $value_0 ? '1' : '0') . ($value_17 === $value_0 ? '1' : '0') . ($value_17 !== $value_0 ? '1' : '0') . ($value_17 < $value_0 ? '1' : '0') . ($value_17 <= $value_0 ? '1' : '0') . ($value_17 > $value_0 ? '1' : '0') . ($value_17 >= $value_0 ? '1' : '0'), ' ';
if ($value_17 < $value_0 || $value_17 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_0 && $value_17 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_0; $other_value = !($value_17 === $value_0); echo $compared_value + $other_value, "\n";
echo '17 1 ', ($value_17 == $value_1 ? '1' : '0') . ($value_17 != $value_1 ? '1' : '0') . ($value_17 === $value_1 ? '1' : '0') . ($value_17 !== $value_1 ? '1' : '0') . ($value_17 < $value_1 ? '1' : '0') . ($value_17 <= $value_1 ? '1' : '0') . ($value_17 > $value_1 ? '1' : '0') . ($value_17 >= $value_1 ? '1' : '0'), ' ';
if ($value_17 < $value_1 || $value_17 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_1 && $value_17 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_1; $other_value = !($value_17 === $value_1); echo $compared_value + $other_value, "\n";
echo '17 2 ', ($value_17 == $value_2 ? '1' : '0') . ($value_17 != $value_2 ? '1' : '0') . ($value_17 === $value_2 ? '1' : '0') . ($value_17 !== $value_2 ? '1' : '0') . ($value_17 < $value_2 ? '1' : '0') . ($value_17 <= $value_2 ? '1' : '0') . ($value_17 > $value_2 ? '1' : '0') . ($value_17 >= $value_2 ? '1' : '0'), ' ';
if ($value_17 < $value_2 || $value_17 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_2 && $value_17 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_2; $other_value = !($value_17 === $value_2); echo $compared_value + $other_value, "\n";
echo '17 3 ', ($value_17 == $value_3 ? '1' : '0') . ($value_17 != $value_3 ? '1' : '0') . ($value_17 === $value_3 ? '1' : '0') . ($value_17 !== $value_3 ? '1' : '0') . ($value_17 < $value_3 ? '1' : '0') . ($value_17 <= $value_3 ? '1' : '0') . ($value_17 > $value_3 ? '1' : '0') . ($value_17 >= $value_3 ? '1' : '0'), ' ';
if ($value_17 < $value_3 || $value_17 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_3 && $value_17 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_3; $other_value = !($value_17 === $value_3); echo $compared_value + $other_value, "\n";
echo '17 4 ', ($value_17 == $value_4 ? '1' : '0') . ($value_17 != $value_4 ? '1' : '0') . ($value_17 === $value_4 ? '1' : '0') . ($value_17 !== $value_4 ? '1' : '0') . ($value_17 < $value_4 ? '1' : '0') . ($value_17 <= $value_4 ? '1' : '0') . ($value_17 > $value_4 ? '1' : '0') . ($value_17 >= $value_4 ? '1' : '0'), ' ';
if ($value_17 < $value_4 || $value_17 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_4 && $value_17 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_4; $other_value = !($value_17 === $value_4); echo $compared_value + $other_value, "\n";
echo '17 5 ', ($value_17 == $value_5 ? '1' : '0') . ($value_17 != $value_5 ? '1' : '0') . ($value_17 === $value_5 ? '1' : '0') . ($value_17 !== $value_5 ? '1' : '0') . ($value_17 < $value_5 ? '1' : '0') . ($value_17 <= $value_5 ? '1' : '0') . ($value_17 > $value_5 ? '1' : '0') . ($value_17 >= $value_5 ? '1' : '0'), ' ';
if ($value_17 < $value_5 || $value_17 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_5 && $value_17 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_5; $other_value = !($value_17 === $value_5); echo $compared_value + $other_value, "\n";
echo '17 6 ', ($value_17 == $value_6 ? '1' : '0') . ($value_17 != $value_6 ? '1' : '0') . ($value_17 === $value_6 ? '1' : '0') . ($value_17 !== $value_6 ? '1' : '0') . ($value_17 < $value_6 ? '1' : '0') . ($value_17 <= $value_6 ? '1' : '0') . ($value_17 > $value_6 ? '1' : '0') . ($value_17 >= $value_6 ? '1' : '0'), ' ';
if ($value_17 < $value_6 || $value_17 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_6 && $value_17 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_6; $other_value = !($value_17 === $value_6); echo $compared_value + $other_value, "\n";
echo '17 7 ', ($value_17 == $value_7 ? '1' : '0') . ($value_17 != $value_7 ? '1' : '0') . ($value_17 === $value_7 ? '1' : '0') . ($value_17 !== $value_7 ? '1' : '0') . ($value_17 < $value_7 ? '1' : '0') . ($value_17 <= $value_7 ? '1' : '0') . ($value_17 > $value_7 ? '1' : '0') . ($value_17 >= $value_7 ? '1' : '0'), ' ';
if ($value_17 < $value_7 || $value_17 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_7 && $value_17 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_7; $other_value = !($value_17 === $value_7); echo $compared_value + $other_value, "\n";
echo '17 8 ', ($value_17 == $value_8 ? '1' : '0') . ($value_17 != $value_8 ? '1' : '0') . ($value_17 === $value_8 ? '1' : '0') . ($value_17 !== $value_8 ? '1' : '0') . ($value_17 < $value_8 ? '1' : '0') . ($value_17 <= $value_8 ? '1' : '0') . ($value_17 > $value_8 ? '1' : '0') . ($value_17 >= $value_8 ? '1' : '0'), ' ';
if ($value_17 < $value_8 || $value_17 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_8 && $value_17 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_8; $other_value = !($value_17 === $value_8); echo $compared_value + $other_value, "\n";
echo '17 9 ', ($value_17 == $value_9 ? '1' : '0') . ($value_17 != $value_9 ? '1' : '0') . ($value_17 === $value_9 ? '1' : '0') . ($value_17 !== $value_9 ? '1' : '0') . ($value_17 < $value_9 ? '1' : '0') . ($value_17 <= $value_9 ? '1' : '0') . ($value_17 > $value_9 ? '1' : '0') . ($value_17 >= $value_9 ? '1' : '0'), ' ';
if ($value_17 < $value_9 || $value_17 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_9 && $value_17 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_9; $other_value = !($value_17 === $value_9); echo $compared_value + $other_value, "\n";
echo '17 10 ', ($value_17 == $value_10 ? '1' : '0') . ($value_17 != $value_10 ? '1' : '0') . ($value_17 === $value_10 ? '1' : '0') . ($value_17 !== $value_10 ? '1' : '0') . ($value_17 < $value_10 ? '1' : '0') . ($value_17 <= $value_10 ? '1' : '0') . ($value_17 > $value_10 ? '1' : '0') . ($value_17 >= $value_10 ? '1' : '0'), ' ';
if ($value_17 < $value_10 || $value_17 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_10 && $value_17 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_10; $other_value = !($value_17 === $value_10); echo $compared_value + $other_value, "\n";
echo '17 11 ', ($value_17 == $value_11 ? '1' : '0') . ($value_17 != $value_11 ? '1' : '0') . ($value_17 === $value_11 ? '1' : '0') . ($value_17 !== $value_11 ? '1' : '0') . ($value_17 < $value_11 ? '1' : '0') . ($value_17 <= $value_11 ? '1' : '0') . ($value_17 > $value_11 ? '1' : '0') . ($value_17 >= $value_11 ? '1' : '0'), ' ';
if ($value_17 < $value_11 || $value_17 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_11 && $value_17 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_11; $other_value = !($value_17 === $value_11); echo $compared_value + $other_value, "\n";
echo '17 12 ', ($value_17 == $value_12 ? '1' : '0') . ($value_17 != $value_12 ? '1' : '0') . ($value_17 === $value_12 ? '1' : '0') . ($value_17 !== $value_12 ? '1' : '0') . ($value_17 < $value_12 ? '1' : '0') . ($value_17 <= $value_12 ? '1' : '0') . ($value_17 > $value_12 ? '1' : '0') . ($value_17 >= $value_12 ? '1' : '0'), ' ';
if ($value_17 < $value_12 || $value_17 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_12 && $value_17 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_12; $other_value = !($value_17 === $value_12); echo $compared_value + $other_value, "\n";
echo '17 13 ', ($value_17 == $value_13 ? '1' : '0') . ($value_17 != $value_13 ? '1' : '0') . ($value_17 === $value_13 ? '1' : '0') . ($value_17 !== $value_13 ? '1' : '0') . ($value_17 < $value_13 ? '1' : '0') . ($value_17 <= $value_13 ? '1' : '0') . ($value_17 > $value_13 ? '1' : '0') . ($value_17 >= $value_13 ? '1' : '0'), ' ';
if ($value_17 < $value_13 || $value_17 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_13 && $value_17 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_13; $other_value = !($value_17 === $value_13); echo $compared_value + $other_value, "\n";
echo '17 14 ', ($value_17 == $value_14 ? '1' : '0') . ($value_17 != $value_14 ? '1' : '0') . ($value_17 === $value_14 ? '1' : '0') . ($value_17 !== $value_14 ? '1' : '0') . ($value_17 < $value_14 ? '1' : '0') . ($value_17 <= $value_14 ? '1' : '0') . ($value_17 > $value_14 ? '1' : '0') . ($value_17 >= $value_14 ? '1' : '0'), ' ';
if ($value_17 < $value_14 || $value_17 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_14 && $value_17 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_14; $other_value = !($value_17 === $value_14); echo $compared_value + $other_value, "\n";
echo '17 15 ', ($value_17 == $value_15 ? '1' : '0') . ($value_17 != $value_15 ? '1' : '0') . ($value_17 === $value_15 ? '1' : '0') . ($value_17 !== $value_15 ? '1' : '0') . ($value_17 < $value_15 ? '1' : '0') . ($value_17 <= $value_15 ? '1' : '0') . ($value_17 > $value_15 ? '1' : '0') . ($value_17 >= $value_15 ? '1' : '0'), ' ';
if ($value_17 < $value_15 || $value_17 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_15 && $value_17 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_15; $other_value = !($value_17 === $value_15); echo $compared_value + $other_value, "\n";
echo '17 16 ', ($value_17 == $value_16 ? '1' : '0') . ($value_17 != $value_16 ? '1' : '0') . ($value_17 === $value_16 ? '1' : '0') . ($value_17 !== $value_16 ? '1' : '0') . ($value_17 < $value_16 ? '1' : '0') . ($value_17 <= $value_16 ? '1' : '0') . ($value_17 > $value_16 ? '1' : '0') . ($value_17 >= $value_16 ? '1' : '0'), ' ';
if ($value_17 < $value_16 || $value_17 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_16 && $value_17 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_16; $other_value = !($value_17 === $value_16); echo $compared_value + $other_value, "\n";
echo '17 17 ', ($value_17 == $value_17 ? '1' : '0') . ($value_17 != $value_17 ? '1' : '0') . ($value_17 === $value_17 ? '1' : '0') . ($value_17 !== $value_17 ? '1' : '0') . ($value_17 < $value_17 ? '1' : '0') . ($value_17 <= $value_17 ? '1' : '0') . ($value_17 > $value_17 ? '1' : '0') . ($value_17 >= $value_17 ? '1' : '0'), ' ';
if ($value_17 < $value_17 || $value_17 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_17 && $value_17 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_17; $other_value = !($value_17 === $value_17); echo $compared_value + $other_value, "\n";
echo '17 18 ', ($value_17 == $value_18 ? '1' : '0') . ($value_17 != $value_18 ? '1' : '0') . ($value_17 === $value_18 ? '1' : '0') . ($value_17 !== $value_18 ? '1' : '0') . ($value_17 < $value_18 ? '1' : '0') . ($value_17 <= $value_18 ? '1' : '0') . ($value_17 > $value_18 ? '1' : '0') . ($value_17 >= $value_18 ? '1' : '0'), ' ';
if ($value_17 < $value_18 || $value_17 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_18 && $value_17 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_18; $other_value = !($value_17 === $value_18); echo $compared_value + $other_value, "\n";
echo '17 19 ', ($value_17 == $value_19 ? '1' : '0') . ($value_17 != $value_19 ? '1' : '0') . ($value_17 === $value_19 ? '1' : '0') . ($value_17 !== $value_19 ? '1' : '0') . ($value_17 < $value_19 ? '1' : '0') . ($value_17 <= $value_19 ? '1' : '0') . ($value_17 > $value_19 ? '1' : '0') . ($value_17 >= $value_19 ? '1' : '0'), ' ';
if ($value_17 < $value_19 || $value_17 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_19 && $value_17 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_19; $other_value = !($value_17 === $value_19); echo $compared_value + $other_value, "\n";
echo '17 20 ', ($value_17 == $value_20 ? '1' : '0') . ($value_17 != $value_20 ? '1' : '0') . ($value_17 === $value_20 ? '1' : '0') . ($value_17 !== $value_20 ? '1' : '0') . ($value_17 < $value_20 ? '1' : '0') . ($value_17 <= $value_20 ? '1' : '0') . ($value_17 > $value_20 ? '1' : '0') . ($value_17 >= $value_20 ? '1' : '0'), ' ';
if ($value_17 < $value_20 || $value_17 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_20 && $value_17 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_20; $other_value = !($value_17 === $value_20); echo $compared_value + $other_value, "\n";
echo '17 21 ', ($value_17 == $value_21 ? '1' : '0') . ($value_17 != $value_21 ? '1' : '0') . ($value_17 === $value_21 ? '1' : '0') . ($value_17 !== $value_21 ? '1' : '0') . ($value_17 < $value_21 ? '1' : '0') . ($value_17 <= $value_21 ? '1' : '0') . ($value_17 > $value_21 ? '1' : '0') . ($value_17 >= $value_21 ? '1' : '0'), ' ';
if ($value_17 < $value_21 || $value_17 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_21 && $value_17 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_21; $other_value = !($value_17 === $value_21); echo $compared_value + $other_value, "\n";
echo '17 22 ', ($value_17 == $value_22 ? '1' : '0') . ($value_17 != $value_22 ? '1' : '0') . ($value_17 === $value_22 ? '1' : '0') . ($value_17 !== $value_22 ? '1' : '0') . ($value_17 < $value_22 ? '1' : '0') . ($value_17 <= $value_22 ? '1' : '0') . ($value_17 > $value_22 ? '1' : '0') . ($value_17 >= $value_22 ? '1' : '0'), ' ';
if ($value_17 < $value_22 || $value_17 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_17 >= $value_22 && $value_17 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_17 <= $value_22; $other_value = !($value_17 === $value_22); echo $compared_value + $other_value, "\n";
echo '18 0 ', ($value_18 == $value_0 ? '1' : '0') . ($value_18 != $value_0 ? '1' : '0') . ($value_18 === $value_0 ? '1' : '0') . ($value_18 !== $value_0 ? '1' : '0') . ($value_18 < $value_0 ? '1' : '0') . ($value_18 <= $value_0 ? '1' : '0') . ($value_18 > $value_0 ? '1' : '0') . ($value_18 >= $value_0 ? '1' : '0'), ' ';
if ($value_18 < $value_0 || $value_18 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_0 && $value_18 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_0; $other_value = !($value_18 === $value_0); echo $compared_value + $other_value, "\n";
echo '18 1 ', ($value_18 == $value_1 ? '1' : '0') . ($value_18 != $value_1 ? '1' : '0') . ($value_18 === $value_1 ? '1' : '0') . ($value_18 !== $value_1 ? '1' : '0') . ($value_18 < $value_1 ? '1' : '0') . ($value_18 <= $value_1 ? '1' : '0') . ($value_18 > $value_1 ? '1' : '0') . ($value_18 >= $value_1 ? '1' : '0'), ' ';
if ($value_18 < $value_1 || $value_18 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_1 && $value_18 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_1; $other_value = !($value_18 === $value_1); echo $compared_value + $other_value, "\n";
echo '18 2 ', ($value_18 == $value_2 ? '1' : '0') . ($value_18 != $value_2 ? '1' : '0') . ($value_18 === $value_2 ? '1' : '0') . ($value_18 !== $value_2 ? '1' : '0') . ($value_18 < $value_2 ? '1' : '0') . ($value_18 <= $value_2 ? '1' : '0') . ($value_18 > $value_2 ? '1' : '0') . ($value_18 >= $value_2 ? '1' : '0'), ' ';
if ($value_18 < $value_2 || $value_18 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_2 && $value_18 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_2; $other_value = !($value_18 === $value_2); echo $compared_value + $other_value, "\n";
echo '18 3 ', ($value_18 == $value_3 ? '1' : '0') . ($value_18 != $value_3 ? '1' : '0') . ($value_18 === $value_3 ? '1' : '0') . ($value_18 !== $value_3 ? '1' : '0') . ($value_18 < $value_3 ? '1' : '0') . ($value_18 <= $value_3 ? '1' : '0') . ($value_18 > $value_3 ? '1' : '0') . ($value_18 >= $value_3 ? '1' : '0'), ' ';
if ($value_18 < $value_3 || $value_18 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_3 && $value_18 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_3; $other_value = !($value_18 === $value_3); echo $compared_value + $other_value, "\n";
echo '18 4 ', ($value_18 == $value_4 ? '1' : '0') . ($value_18 != $value_4 ? '1' : '0') . ($value_18 === $value_4 ? '1' : '0') . ($value_18 !== $value_4 ? '1' : '0') . ($value_18 < $value_4 ? '1' : '0') . ($value_18 <= $value_4 ? '1' : '0') . ($value_18 > $value_4 ? '1' : '0') . ($value_18 >= $value_4 ? '1' : '0'), ' ';
if ($value_18 < $value_4 || $value_18 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_4 && $value_18 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_4; $other_value = !($value_18 === $value_4); echo $compared_value + $other_value, "\n";
echo '18 5 ', ($value_18 == $value_5 ? '1' : '0') . ($value_18 != $value_5 ? '1' : '0') . ($value_18 === $value_5 ? '1' : '0') . ($value_18 !== $value_5 ? '1' : '0') . ($value_18 < $value_5 ? '1' : '0') . ($value_18 <= $value_5 ? '1' : '0') . ($value_18 > $value_5 ? '1' : '0') . ($value_18 >= $value_5 ? '1' : '0'), ' ';
if ($value_18 < $value_5 || $value_18 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_5 && $value_18 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_5; $other_value = !($value_18 === $value_5); echo $compared_value + $other_value, "\n";
echo '18 6 ', ($value_18 == $value_6 ? '1' : '0') . ($value_18 != $value_6 ? '1' : '0') . ($value_18 === $value_6 ? '1' : '0') . ($value_18 !== $value_6 ? '1' : '0') . ($value_18 < $value_6 ? '1' : '0') . ($value_18 <= $value_6 ? '1' : '0') . ($value_18 > $value_6 ? '1' : '0') . ($value_18 >= $value_6 ? '1' : '0'), ' ';
if ($value_18 < $value_6 || $value_18 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_6 && $value_18 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_6; $other_value = !($value_18 === $value_6); echo $compared_value + $other_value, "\n";
echo '18 7 ', ($value_18 == $value_7 ? '1' : '0') . ($value_18 != $value_7 ? '1' : '0') . ($value_18 === $value_7 ? '1' : '0') . ($value_18 !== $value_7 ? '1' : '0') . ($value_18 < $value_7 ? '1' : '0') . ($value_18 <= $value_7 ? '1' : '0') . ($value_18 > $value_7 ? '1' : '0') . ($value_18 >= $value_7 ? '1' : '0'), ' ';
if ($value_18 < $value_7 || $value_18 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_7 && $value_18 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_7; $other_value = !($value_18 === $value_7); echo $compared_value + $other_value, "\n";
echo '18 8 ', ($value_18 == $value_8 ? '1' : '0') . ($value_18 != $value_8 ? '1' : '0') . ($value_18 === $value_8 ? '1' : '0') . ($value_18 !== $value_8 ? '1' : '0') . ($value_18 < $value_8 ? '1' : '0') . ($value_18 <= $value_8 ? '1' : '0') . ($value_18 > $value_8 ? '1' : '0') . ($value_18 >= $value_8 ? '1' : '0'), ' ';
if ($value_18 < $value_8 || $value_18 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_8 && $value_18 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_8; $other_value = !($value_18 === $value_8); echo $compared_value + $other_value, "\n";
echo '18 9 ', ($value_18 == $value_9 ? '1' : '0') . ($value_18 != $value_9 ? '1' : '0') . ($value_18 === $value_9 ? '1' : '0') . ($value_18 !== $value_9 ? '1' : '0') . ($value_18 < $value_9 ? '1' : '0') . ($value_18 <= $value_9 ? '1' : '0') . ($value_18 > $value_9 ? '1' : '0') . ($value_18 >= $value_9 ? '1' : '0'), ' ';
if ($value_18 < $value_9 || $value_18 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_9 && $value_18 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_9; $other_value = !($value_18 === $value_9); echo $compared_value + $other_value, "\n";
echo '18 10 ', ($value_18 == $value_10 ? '1' : '0') . ($value_18 != $value_10 ? '1' : '0') . ($value_18 === $value_10 ? '1' : '0') . ($value_18 !== $value_10 ? '1' : '0') . ($value_18 < $value_10 ? '1' : '0') . ($value_18 <= $value_10 ? '1' : '0') . ($value_18 > $value_10 ? '1' : '0') . ($value_18 >= $value_10 ? '1' : '0'), ' ';
if ($value_18 < $value_10 || $value_18 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_10 && $value_18 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_10; $other_value = !($value_18 === $value_10); echo $compared_value + $other_value, "\n";
echo '18 11 ', ($value_18 == $value_11 ? '1' : '0') . ($value_18 != $value_11 ? '1' : '0') . ($value_18 === $value_11 ? '1' : '0') . ($value_18 !== $value_11 ? '1' : '0') . ($value_18 < $value_11 ? '1' : '0') . ($value_18 <= $value_11 ? '1' : '0') . ($value_18 > $value_11 ? '1' : '0') . ($value_18 >= $value_11 ? '1' : '0'), ' ';
if ($value_18 < $value_11 || $value_18 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_11 && $value_18 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_11; $other_value = !($value_18 === $value_11); echo $compared_value + $other_value, "\n";
echo '18 12 ', ($value_18 == $value_12 ? '1' : '0') . ($value_18 != $value_12 ? '1' : '0') . ($value_18 === $value_12 ? '1' : '0') . ($value_18 !== $value_12 ? '1' : '0') . ($value_18 < $value_12 ? '1' : '0') . ($value_18 <= $value_12 ? '1' : '0') . ($value_18 > $value_12 ? '1' : '0') . ($value_18 >= $value_12 ? '1' : '0'), ' ';
if ($value_18 < $value_12 || $value_18 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_12 && $value_18 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_12; $other_value = !($value_18 === $value_12); echo $compared_value + $other_value, "\n";
echo '18 13 ', ($value_18 == $value_13 ? '1' : '0') . ($value_18 != $value_13 ? '1' : '0') . ($value_18 === $value_13 ? '1' : '0') . ($value_18 !== $value_13 ? '1' : '0') . ($value_18 < $value_13 ? '1' : '0') . ($value_18 <= $value_13 ? '1' : '0') . ($value_18 > $value_13 ? '1' : '0') . ($value_18 >= $value_13 ? '1' : '0'), ' ';
if ($value_18 < $value_13 || $value_18 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_13 && $value_18 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_13; $other_value = !($value_18 === $value_13); echo $compared_value + $other_value, "\n";
echo '18 14 ', ($value_18 == $value_14 ? '1' : '0') . ($value_18 != $value_14 ? '1' : '0') . ($value_18 === $value_14 ? '1' : '0') . ($value_18 !== $value_14 ? '1' : '0') . ($value_18 < $value_14 ? '1' : '0') . ($value_18 <= $value_14 ? '1' : '0') . ($value_18 > $value_14 ? '1' : '0') . ($value_18 >= $value_14 ? '1' : '0'), ' ';
if ($value_18 < $value_14 || $value_18 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_14 && $value_18 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_14; $other_value = !($value_18 === $value_14); echo $compared_value + $other_value, "\n";
echo '18 15 ', ($value_18 == $value_15 ? '1' : '0') . ($value_18 != $value_15 ? '1' : '0') . ($value_18 === $value_15 ? '1' : '0') . ($value_18 !== $value_15 ? '1' : '0') . ($value_18 < $value_15 ? '1' : '0') . ($value_18 <= $value_15 ? '1' : '0') . ($value_18 > $value_15 ? '1' : '0') . ($value_18 >= $value_15 ? '1' : '0'), ' ';
if ($value_18 < $value_15 || $value_18 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_15 && $value_18 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_15; $other_value = !($value_18 === $value_15); echo $compared_value + $other_value, "\n";
echo '18 16 ', ($value_18 == $value_16 ? '1' : '0') . ($value_18 != $value_16 ? '1' : '0') . ($value_18 === $value_16 ? '1' : '0') . ($value_18 !== $value_16 ? '1' : '0') . ($value_18 < $value_16 ? '1' : '0') . ($value_18 <= $value_16 ? '1' : '0') . ($value_18 > $value_16 ? '1' : '0') . ($value_18 >= $value_16 ? '1' : '0'), ' ';
if ($value_18 < $value_16 || $value_18 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_16 && $value_18 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_16; $other_value = !($value_18 === $value_16); echo $compared_value + $other_value, "\n";
echo '18 17 ', ($value_18 == $value_17 ? '1' : '0') . ($value_18 != $value_17 ? '1' : '0') . ($value_18 === $value_17 ? '1' : '0') . ($value_18 !== $value_17 ? '1' : '0') . ($value_18 < $value_17 ? '1' : '0') . ($value_18 <= $value_17 ? '1' : '0') . ($value_18 > $value_17 ? '1' : '0') . ($value_18 >= $value_17 ? '1' : '0'), ' ';
if ($value_18 < $value_17 || $value_18 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_17 && $value_18 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_17; $other_value = !($value_18 === $value_17); echo $compared_value + $other_value, "\n";
echo '18 18 ', ($value_18 == $value_18 ? '1' : '0') . ($value_18 != $value_18 ? '1' : '0') . ($value_18 === $value_18 ? '1' : '0') . ($value_18 !== $value_18 ? '1' : '0') . ($value_18 < $value_18 ? '1' : '0') . ($value_18 <= $value_18 ? '1' : '0') . ($value_18 > $value_18 ? '1' : '0') . ($value_18 >= $value_18 ? '1' : '0'), ' ';
if ($value_18 < $value_18 || $value_18 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_18 && $value_18 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_18; $other_value = !($value_18 === $value_18); echo $compared_value + $other_value, "\n";
echo '18 19 ', ($value_18 == $value_19 ? '1' : '0') . ($value_18 != $value_19 ? '1' : '0') . ($value_18 === $value_19 ? '1' : '0') . ($value_18 !== $value_19 ? '1' : '0') . ($value_18 < $value_19 ? '1' : '0') . ($value_18 <= $value_19 ? '1' : '0') . ($value_18 > $value_19 ? '1' : '0') . ($value_18 >= $value_19 ? '1' : '0'), ' ';
if ($value_18 < $value_19 || $value_18 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_19 && $value_18 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_19; $other_value = !($value_18 === $value_19); echo $compared_value + $other_value, "\n";
echo '18 20 ', ($value_18 == $value_20 ? '1' : '0') . ($value_18 != $value_20 ? '1' : '0') . ($value_18 === $value_20 ? '1' : '0') . ($value_18 !== $value_20 ? '1' : '0') . ($value_18 < $value_20 ? '1' : '0') . ($value_18 <= $value_20 ? '1' : '0') . ($value_18 > $value_20 ? '1' : '0') . ($value_18 >= $value_20 ? '1' : '0'), ' ';
if ($value_18 < $value_20 || $value_18 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_20 && $value_18 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_20; $other_value = !($value_18 === $value_20); echo $compared_value + $other_value, "\n";
echo '18 21 ', ($value_18 == $value_21 ? '1' : '0') . ($value_18 != $value_21 ? '1' : '0') . ($value_18 === $value_21 ? '1' : '0') . ($value_18 !== $value_21 ? '1' : '0') . ($value_18 < $value_21 ? '1' : '0') . ($value_18 <= $value_21 ? '1' : '0') . ($value_18 > $value_21 ? '1' : '0') . ($value_18 >= $value_21 ? '1' : '0'), ' ';
if ($value_18 < $value_21 || $value_18 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_21 && $value_18 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_21; $other_value = !($value_18 === $value_21); echo $compared_value + $other_value, "\n";
echo '18 22 ', ($value_18 == $value_22 ? '1' : '0') . ($value_18 != $value_22 ? '1' : '0') . ($value_18 === $value_22 ? '1' : '0') . ($value_18 !== $value_22 ? '1' : '0') . ($value_18 < $value_22 ? '1' : '0') . ($value_18 <= $value_22 ? '1' : '0') . ($value_18 > $value_22 ? '1' : '0') . ($value_18 >= $value_22 ? '1' : '0'), ' ';
if ($value_18 < $value_22 || $value_18 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_18 >= $value_22 && $value_18 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_18 <= $value_22; $other_value = !($value_18 === $value_22); echo $compared_value + $other_value, "\n";
echo '19 0 ', ($value_19 == $value_0 ? '1' : '0') . ($value_19 != $value_0 ? '1' : '0') . ($value_19 === $value_0 ? '1' : '0') . ($value_19 !== $value_0 ? '1' : '0') . ($value_19 < $value_0 ? '1' : '0') . ($value_19 <= $value_0 ? '1' : '0') . ($value_19 > $value_0 ? '1' : '0') . ($value_19 >= $value_0 ? '1' : '0'), ' ';
if ($value_19 < $value_0 || $value_19 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_0 && $value_19 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_0; $other_value = !($value_19 === $value_0); echo $compared_value + $other_value, "\n";
echo '19 1 ', ($value_19 == $value_1 ? '1' : '0') . ($value_19 != $value_1 ? '1' : '0') . ($value_19 === $value_1 ? '1' : '0') . ($value_19 !== $value_1 ? '1' : '0') . ($value_19 < $value_1 ? '1' : '0') . ($value_19 <= $value_1 ? '1' : '0') . ($value_19 > $value_1 ? '1' : '0') . ($value_19 >= $value_1 ? '1' : '0'), ' ';
if ($value_19 < $value_1 || $value_19 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_1 && $value_19 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_1; $other_value = !($value_19 === $value_1); echo $compared_value + $other_value, "\n";
echo '19 2 ', ($value_19 == $value_2 ? '1' : '0') . ($value_19 != $value_2 ? '1' : '0') . ($value_19 === $value_2 ? '1' : '0') . ($value_19 !== $value_2 ? '1' : '0') . ($value_19 < $value_2 ? '1' : '0') . ($value_19 <= $value_2 ? '1' : '0') . ($value_19 > $value_2 ? '1' : '0') . ($value_19 >= $value_2 ? '1' : '0'), ' ';
if ($value_19 < $value_2 || $value_19 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_2 && $value_19 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_2; $other_value = !($value_19 === $value_2); echo $compared_value + $other_value, "\n";
echo '19 3 ', ($value_19 == $value_3 ? '1' : '0') . ($value_19 != $value_3 ? '1' : '0') . ($value_19 === $value_3 ? '1' : '0') . ($value_19 !== $value_3 ? '1' : '0') . ($value_19 < $value_3 ? '1' : '0') . ($value_19 <= $value_3 ? '1' : '0') . ($value_19 > $value_3 ? '1' : '0') . ($value_19 >= $value_3 ? '1' : '0'), ' ';
if ($value_19 < $value_3 || $value_19 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_3 && $value_19 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_3; $other_value = !($value_19 === $value_3); echo $compared_value + $other_value, "\n";
echo '19 4 ', ($value_19 == $value_4 ? '1' : '0') . ($value_19 != $value_4 ? '1' : '0') . ($value_19 === $value_4 ? '1' : '0') . ($value_19 !== $value_4 ? '1' : '0') . ($value_19 < $value_4 ? '1' : '0') . ($value_19 <= $value_4 ? '1' : '0') . ($value_19 > $value_4 ? '1' : '0') . ($value_19 >= $value_4 ? '1' : '0'), ' ';
if ($value_19 < $value_4 || $value_19 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_4 && $value_19 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_4; $other_value = !($value_19 === $value_4); echo $compared_value + $other_value, "\n";
echo '19 5 ', ($value_19 == $value_5 ? '1' : '0') . ($value_19 != $value_5 ? '1' : '0') . ($value_19 === $value_5 ? '1' : '0') . ($value_19 !== $value_5 ? '1' : '0') . ($value_19 < $value_5 ? '1' : '0') . ($value_19 <= $value_5 ? '1' : '0') . ($value_19 > $value_5 ? '1' : '0') . ($value_19 >= $value_5 ? '1' : '0'), ' ';
if ($value_19 < $value_5 || $value_19 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_5 && $value_19 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_5; $other_value = !($value_19 === $value_5); echo $compared_value + $other_value, "\n";
echo '19 6 ', ($value_19 == $value_6 ? '1' : '0') . ($value_19 != $value_6 ? '1' : '0') . ($value_19 === $value_6 ? '1' : '0') . ($value_19 !== $value_6 ? '1' : '0') . ($value_19 < $value_6 ? '1' : '0') . ($value_19 <= $value_6 ? '1' : '0') . ($value_19 > $value_6 ? '1' : '0') . ($value_19 >= $value_6 ? '1' : '0'), ' ';
if ($value_19 < $value_6 || $value_19 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_6 && $value_19 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_6; $other_value = !($value_19 === $value_6); echo $compared_value + $other_value, "\n";
echo '19 7 ', ($value_19 == $value_7 ? '1' : '0') . ($value_19 != $value_7 ? '1' : '0') . ($value_19 === $value_7 ? '1' : '0') . ($value_19 !== $value_7 ? '1' : '0') . ($value_19 < $value_7 ? '1' : '0') . ($value_19 <= $value_7 ? '1' : '0') . ($value_19 > $value_7 ? '1' : '0') . ($value_19 >= $value_7 ? '1' : '0'), ' ';
if ($value_19 < $value_7 || $value_19 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_7 && $value_19 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_7; $other_value = !($value_19 === $value_7); echo $compared_value + $other_value, "\n";
echo '19 8 ', ($value_19 == $value_8 ? '1' : '0') . ($value_19 != $value_8 ? '1' : '0') . ($value_19 === $value_8 ? '1' : '0') . ($value_19 !== $value_8 ? '1' : '0') . ($value_19 < $value_8 ? '1' : '0') . ($value_19 <= $value_8 ? '1' : '0') . ($value_19 > $value_8 ? '1' : '0') . ($value_19 >= $value_8 ? '1' : '0'), ' ';
if ($value_19 < $value_8 || $value_19 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_8 && $value_19 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_8; $other_value = !($value_19 === $value_8); echo $compared_value + $other_value, "\n";
echo '19 9 ', ($value_19 == $value_9 ? '1' : '0') . ($value_19 != $value_9 ? '1' : '0') . ($value_19 === $value_9 ? '1' : '0') . ($value_19 !== $value_9 ? '1' : '0') . ($value_19 < $value_9 ? '1' : '0') . ($value_19 <= $value_9 ? '1' : '0') . ($value_19 > $value_9 ? '1' : '0') . ($value_19 >= $value_9 ? '1' : '0'), ' ';
if ($value_19 < $value_9 || $value_19 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_9 && $value_19 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_9; $other_value = !($value_19 === $value_9); echo $compared_value + $other_value, "\n";
echo '19 10 ', ($value_19 == $value_10 ? '1' : '0') . ($value_19 != $value_10 ? '1' : '0') . ($value_19 === $value_10 ? '1' : '0') . ($value_19 !== $value_10 ? '1' : '0') . ($value_19 < $value_10 ? '1' : '0') . ($value_19 <= $value_10 ? '1' : '0') . ($value_19 > $value_10 ? '1' : '0') . ($value_19 >= $value_10 ? '1' : '0'), ' ';
if ($value_19 < $value_10 || $value_19 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_10 && $value_19 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_10; $other_value = !($value_19 === $value_10); echo $compared_value + $other_value, "\n";
echo '19 11 ', ($value_19 == $value_11 ? '1' : '0') . ($value_19 != $value_11 ? '1' : '0') . ($value_19 === $value_11 ? '1' : '0') . ($value_19 !== $value_11 ? '1' : '0') . ($value_19 < $value_11 ? '1' : '0') . ($value_19 <= $value_11 ? '1' : '0') . ($value_19 > $value_11 ? '1' : '0') . ($value_19 >= $value_11 ? '1' : '0'), ' ';
if ($value_19 < $value_11 || $value_19 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_11 && $value_19 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_11; $other_value = !($value_19 === $value_11); echo $compared_value + $other_value, "\n";
echo '19 12 ', ($value_19 == $value_12 ? '1' : '0') . ($value_19 != $value_12 ? '1' : '0') . ($value_19 === $value_12 ? '1' : '0') . ($value_19 !== $value_12 ? '1' : '0') . ($value_19 < $value_12 ? '1' : '0') . ($value_19 <= $value_12 ? '1' : '0') . ($value_19 > $value_12 ? '1' : '0') . ($value_19 >= $value_12 ? '1' : '0'), ' ';
if ($value_19 < $value_12 || $value_19 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_12 && $value_19 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_12; $other_value = !($value_19 === $value_12); echo $compared_value + $other_value, "\n";
echo '19 13 ', ($value_19 == $value_13 ? '1' : '0') . ($value_19 != $value_13 ? '1' : '0') . ($value_19 === $value_13 ? '1' : '0') . ($value_19 !== $value_13 ? '1' : '0') . ($value_19 < $value_13 ? '1' : '0') . ($value_19 <= $value_13 ? '1' : '0') . ($value_19 > $value_13 ? '1' : '0') . ($value_19 >= $value_13 ? '1' : '0'), ' ';
if ($value_19 < $value_13 || $value_19 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_13 && $value_19 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_13; $other_value = !($value_19 === $value_13); echo $compared_value + $other_value, "\n";
echo '19 14 ', ($value_19 == $value_14 ? '1' : '0') . ($value_19 != $value_14 ? '1' : '0') . ($value_19 === $value_14 ? '1' : '0') . ($value_19 !== $value_14 ? '1' : '0') . ($value_19 < $value_14 ? '1' : '0') . ($value_19 <= $value_14 ? '1' : '0') . ($value_19 > $value_14 ? '1' : '0') . ($value_19 >= $value_14 ? '1' : '0'), ' ';
if ($value_19 < $value_14 || $value_19 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_14 && $value_19 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_14; $other_value = !($value_19 === $value_14); echo $compared_value + $other_value, "\n";
echo '19 15 ', ($value_19 == $value_15 ? '1' : '0') . ($value_19 != $value_15 ? '1' : '0') . ($value_19 === $value_15 ? '1' : '0') . ($value_19 !== $value_15 ? '1' : '0') . ($value_19 < $value_15 ? '1' : '0') . ($value_19 <= $value_15 ? '1' : '0') . ($value_19 > $value_15 ? '1' : '0') . ($value_19 >= $value_15 ? '1' : '0'), ' ';
if ($value_19 < $value_15 || $value_19 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_15 && $value_19 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_15; $other_value = !($value_19 === $value_15); echo $compared_value + $other_value, "\n";
echo '19 16 ', ($value_19 == $value_16 ? '1' : '0') . ($value_19 != $value_16 ? '1' : '0') . ($value_19 === $value_16 ? '1' : '0') . ($value_19 !== $value_16 ? '1' : '0') . ($value_19 < $value_16 ? '1' : '0') . ($value_19 <= $value_16 ? '1' : '0') . ($value_19 > $value_16 ? '1' : '0') . ($value_19 >= $value_16 ? '1' : '0'), ' ';
if ($value_19 < $value_16 || $value_19 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_16 && $value_19 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_16; $other_value = !($value_19 === $value_16); echo $compared_value + $other_value, "\n";
echo '19 17 ', ($value_19 == $value_17 ? '1' : '0') . ($value_19 != $value_17 ? '1' : '0') . ($value_19 === $value_17 ? '1' : '0') . ($value_19 !== $value_17 ? '1' : '0') . ($value_19 < $value_17 ? '1' : '0') . ($value_19 <= $value_17 ? '1' : '0') . ($value_19 > $value_17 ? '1' : '0') . ($value_19 >= $value_17 ? '1' : '0'), ' ';
if ($value_19 < $value_17 || $value_19 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_17 && $value_19 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_17; $other_value = !($value_19 === $value_17); echo $compared_value + $other_value, "\n";
echo '19 18 ', ($value_19 == $value_18 ? '1' : '0') . ($value_19 != $value_18 ? '1' : '0') . ($value_19 === $value_18 ? '1' : '0') . ($value_19 !== $value_18 ? '1' : '0') . ($value_19 < $value_18 ? '1' : '0') . ($value_19 <= $value_18 ? '1' : '0') . ($value_19 > $value_18 ? '1' : '0') . ($value_19 >= $value_18 ? '1' : '0'), ' ';
if ($value_19 < $value_18 || $value_19 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_18 && $value_19 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_18; $other_value = !($value_19 === $value_18); echo $compared_value + $other_value, "\n";
echo '19 19 ', ($value_19 == $value_19 ? '1' : '0') . ($value_19 != $value_19 ? '1' : '0') . ($value_19 === $value_19 ? '1' : '0') . ($value_19 !== $value_19 ? '1' : '0') . ($value_19 < $value_19 ? '1' : '0') . ($value_19 <= $value_19 ? '1' : '0') . ($value_19 > $value_19 ? '1' : '0') . ($value_19 >= $value_19 ? '1' : '0'), ' ';
if ($value_19 < $value_19 || $value_19 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_19 && $value_19 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_19; $other_value = !($value_19 === $value_19); echo $compared_value + $other_value, "\n";
echo '19 20 ', ($value_19 == $value_20 ? '1' : '0') . ($value_19 != $value_20 ? '1' : '0') . ($value_19 === $value_20 ? '1' : '0') . ($value_19 !== $value_20 ? '1' : '0') . ($value_19 < $value_20 ? '1' : '0') . ($value_19 <= $value_20 ? '1' : '0') . ($value_19 > $value_20 ? '1' : '0') . ($value_19 >= $value_20 ? '1' : '0'), ' ';
if ($value_19 < $value_20 || $value_19 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_20 && $value_19 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_20; $other_value = !($value_19 === $value_20); echo $compared_value + $other_value, "\n";
echo '19 21 ', ($value_19 == $value_21 ? '1' : '0') . ($value_19 != $value_21 ? '1' : '0') . ($value_19 === $value_21 ? '1' : '0') . ($value_19 !== $value_21 ? '1' : '0') . ($value_19 < $value_21 ? '1' : '0') . ($value_19 <= $value_21 ? '1' : '0') . ($value_19 > $value_21 ? '1' : '0') . ($value_19 >= $value_21 ? '1' : '0'), ' ';
if ($value_19 < $value_21 || $value_19 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_21 && $value_19 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_21; $other_value = !($value_19 === $value_21); echo $compared_value + $other_value, "\n";
echo '19 22 ', ($value_19 == $value_22 ? '1' : '0') . ($value_19 != $value_22 ? '1' : '0') . ($value_19 === $value_22 ? '1' : '0') . ($value_19 !== $value_22 ? '1' : '0') . ($value_19 < $value_22 ? '1' : '0') . ($value_19 <= $value_22 ? '1' : '0') . ($value_19 > $value_22 ? '1' : '0') . ($value_19 >= $value_22 ? '1' : '0'), ' ';
if ($value_19 < $value_22 || $value_19 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_19 >= $value_22 && $value_19 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_19 <= $value_22; $other_value = !($value_19 === $value_22); echo $compared_value + $other_value, "\n";
echo '20 0 ', ($value_20 == $value_0 ? '1' : '0') . ($value_20 != $value_0 ? '1' : '0') . ($value_20 === $value_0 ? '1' : '0') . ($value_20 !== $value_0 ? '1' : '0') . ($value_20 < $value_0 ? '1' : '0') . ($value_20 <= $value_0 ? '1' : '0') . ($value_20 > $value_0 ? '1' : '0') . ($value_20 >= $value_0 ? '1' : '0'), ' ';
if ($value_20 < $value_0 || $value_20 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_0 && $value_20 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_0; $other_value = !($value_20 === $value_0); echo $compared_value + $other_value, "\n";
echo '20 1 ', ($value_20 == $value_1 ? '1' : '0') . ($value_20 != $value_1 ? '1' : '0') . ($value_20 === $value_1 ? '1' : '0') . ($value_20 !== $value_1 ? '1' : '0') . ($value_20 < $value_1 ? '1' : '0') . ($value_20 <= $value_1 ? '1' : '0') . ($value_20 > $value_1 ? '1' : '0') . ($value_20 >= $value_1 ? '1' : '0'), ' ';
if ($value_20 < $value_1 || $value_20 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_1 && $value_20 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_1; $other_value = !($value_20 === $value_1); echo $compared_value + $other_value, "\n";
echo '20 2 ', ($value_20 == $value_2 ? '1' : '0') . ($value_20 != $value_2 ? '1' : '0') . ($value_20 === $value_2 ? '1' : '0') . ($value_20 !== $value_2 ? '1' : '0') . ($value_20 < $value_2 ? '1' : '0') . ($value_20 <= $value_2 ? '1' : '0') . ($value_20 > $value_2 ? '1' : '0') . ($value_20 >= $value_2 ? '1' : '0'), ' ';
if ($value_20 < $value_2 || $value_20 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_2 && $value_20 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_2; $other_value = !($value_20 === $value_2); echo $compared_value + $other_value, "\n";
echo '20 3 ', ($value_20 == $value_3 ? '1' : '0') . ($value_20 != $value_3 ? '1' : '0') . ($value_20 === $value_3 ? '1' : '0') . ($value_20 !== $value_3 ? '1' : '0') . ($value_20 < $value_3 ? '1' : '0') . ($value_20 <= $value_3 ? '1' : '0') . ($value_20 > $value_3 ? '1' : '0') . ($value_20 >= $value_3 ? '1' : '0'), ' ';
if ($value_20 < $value_3 || $value_20 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_3 && $value_20 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_3; $other_value = !($value_20 === $value_3); echo $compared_value + $other_value, "\n";
echo '20 4 ', ($value_20 == $value_4 ? '1' : '0') . ($value_20 != $value_4 ? '1' : '0') . ($value_20 === $value_4 ? '1' : '0') . ($value_20 !== $value_4 ? '1' : '0') . ($value_20 < $value_4 ? '1' : '0') . ($value_20 <= $value_4 ? '1' : '0') . ($value_20 > $value_4 ? '1' : '0') . ($value_20 >= $value_4 ? '1' : '0'), ' ';
if ($value_20 < $value_4 || $value_20 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_4 && $value_20 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_4; $other_value = !($value_20 === $value_4); echo $compared_value + $other_value, "\n";
echo '20 5 ', ($value_20 == $value_5 ? '1' : '0') . ($value_20 != $value_5 ? '1' : '0') . ($value_20 === $value_5 ? '1' : '0') . ($value_20 !== $value_5 ? '1' : '0') . ($value_20 < $value_5 ? '1' : '0') . ($value_20 <= $value_5 ? '1' : '0') . ($value_20 > $value_5 ? '1' : '0') . ($value_20 >= $value_5 ? '1' : '0'), ' ';
if ($value_20 < $value_5 || $value_20 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_5 && $value_20 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_5; $other_value = !($value_20 === $value_5); echo $compared_value + $other_value, "\n";
echo '20 6 ', ($value_20 == $value_6 ? '1' : '0') . ($value_20 != $value_6 ? '1' : '0') . ($value_20 === $value_6 ? '1' : '0') . ($value_20 !== $value_6 ? '1' : '0') . ($value_20 < $value_6 ? '1' : '0') . ($value_20 <= $value_6 ? '1' : '0') . ($value_20 > $value_6 ? '1' : '0') . ($value_20 >= $value_6 ? '1' : '0'), ' ';
if ($value_20 < $value_6 || $value_20 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_6 && $value_20 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_6; $other_value = !($value_20 === $value_6); echo $compared_value + $other_value, "\n";
echo '20 7 ', ($value_20 == $value_7 ? '1' : '0') . ($value_20 != $value_7 ? '1' : '0') . ($value_20 === $value_7 ? '1' : '0') . ($value_20 !== $value_7 ? '1' : '0') . ($value_20 < $value_7 ? '1' : '0') . ($value_20 <= $value_7 ? '1' : '0') . ($value_20 > $value_7 ? '1' : '0') . ($value_20 >= $value_7 ? '1' : '0'), ' ';
if ($value_20 < $value_7 || $value_20 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_7 && $value_20 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_7; $other_value = !($value_20 === $value_7); echo $compared_value + $other_value, "\n";
echo '20 8 ', ($value_20 == $value_8 ? '1' : '0') . ($value_20 != $value_8 ? '1' : '0') . ($value_20 === $value_8 ? '1' : '0') . ($value_20 !== $value_8 ? '1' : '0') . ($value_20 < $value_8 ? '1' : '0') . ($value_20 <= $value_8 ? '1' : '0') . ($value_20 > $value_8 ? '1' : '0') . ($value_20 >= $value_8 ? '1' : '0'), ' ';
if ($value_20 < $value_8 || $value_20 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_8 && $value_20 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_8; $other_value = !($value_20 === $value_8); echo $compared_value + $other_value, "\n";
echo '20 9 ', ($value_20 == $value_9 ? '1' : '0') . ($value_20 != $value_9 ? '1' : '0') . ($value_20 === $value_9 ? '1' : '0') . ($value_20 !== $value_9 ? '1' : '0') . ($value_20 < $value_9 ? '1' : '0') . ($value_20 <= $value_9 ? '1' : '0') . ($value_20 > $value_9 ? '1' : '0') . ($value_20 >= $value_9 ? '1' : '0'), ' ';
if ($value_20 < $value_9 || $value_20 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_9 && $value_20 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_9; $other_value = !($value_20 === $value_9); echo $compared_value + $other_value, "\n";
echo '20 10 ', ($value_20 == $value_10 ? '1' : '0') . ($value_20 != $value_10 ? '1' : '0') . ($value_20 === $value_10 ? '1' : '0') . ($value_20 !== $value_10 ? '1' : '0') . ($value_20 < $value_10 ? '1' : '0') . ($value_20 <= $value_10 ? '1' : '0') . ($value_20 > $value_10 ? '1' : '0') . ($value_20 >= $value_10 ? '1' : '0'), ' ';
if ($value_20 < $value_10 || $value_20 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_10 && $value_20 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_10; $other_value = !($value_20 === $value_10); echo $compared_value + $other_value, "\n";
echo '20 11 ', ($value_20 == $value_11 ? '1' : '0') . ($value_20 != $value_11 ? '1' : '0') . ($value_20 === $value_11 ? '1' : '0') . ($value_20 !== $value_11 ? '1' : '0') . ($value_20 < $value_11 ? '1' : '0') . ($value_20 <= $value_11 ? '1' : '0') . ($value_20 > $value_11 ? '1' : '0') . ($value_20 >= $value_11 ? '1' : '0'), ' ';
if ($value_20 < $value_11 || $value_20 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_11 && $value_20 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_11; $other_value = !($value_20 === $value_11); echo $compared_value + $other_value, "\n";
echo '20 12 ', ($value_20 == $value_12 ? '1' : '0') . ($value_20 != $value_12 ? '1' : '0') . ($value_20 === $value_12 ? '1' : '0') . ($value_20 !== $value_12 ? '1' : '0') . ($value_20 < $value_12 ? '1' : '0') . ($value_20 <= $value_12 ? '1' : '0') . ($value_20 > $value_12 ? '1' : '0') . ($value_20 >= $value_12 ? '1' : '0'), ' ';
if ($value_20 < $value_12 || $value_20 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_12 && $value_20 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_12; $other_value = !($value_20 === $value_12); echo $compared_value + $other_value, "\n";
echo '20 13 ', ($value_20 == $value_13 ? '1' : '0') . ($value_20 != $value_13 ? '1' : '0') . ($value_20 === $value_13 ? '1' : '0') . ($value_20 !== $value_13 ? '1' : '0') . ($value_20 < $value_13 ? '1' : '0') . ($value_20 <= $value_13 ? '1' : '0') . ($value_20 > $value_13 ? '1' : '0') . ($value_20 >= $value_13 ? '1' : '0'), ' ';
if ($value_20 < $value_13 || $value_20 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_13 && $value_20 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_13; $other_value = !($value_20 === $value_13); echo $compared_value + $other_value, "\n";
echo '20 14 ', ($value_20 == $value_14 ? '1' : '0') . ($value_20 != $value_14 ? '1' : '0') . ($value_20 === $value_14 ? '1' : '0') . ($value_20 !== $value_14 ? '1' : '0') . ($value_20 < $value_14 ? '1' : '0') . ($value_20 <= $value_14 ? '1' : '0') . ($value_20 > $value_14 ? '1' : '0') . ($value_20 >= $value_14 ? '1' : '0'), ' ';
if ($value_20 < $value_14 || $value_20 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_14 && $value_20 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_14; $other_value = !($value_20 === $value_14); echo $compared_value + $other_value, "\n";
echo '20 15 ', ($value_20 == $value_15 ? '1' : '0') . ($value_20 != $value_15 ? '1' : '0') . ($value_20 === $value_15 ? '1' : '0') . ($value_20 !== $value_15 ? '1' : '0') . ($value_20 < $value_15 ? '1' : '0') . ($value_20 <= $value_15 ? '1' : '0') . ($value_20 > $value_15 ? '1' : '0') . ($value_20 >= $value_15 ? '1' : '0'), ' ';
if ($value_20 < $value_15 || $value_20 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_15 && $value_20 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_15; $other_value = !($value_20 === $value_15); echo $compared_value + $other_value, "\n";
echo '20 16 ', ($value_20 == $value_16 ? '1' : '0') . ($value_20 != $value_16 ? '1' : '0') . ($value_20 === $value_16 ? '1' : '0') . ($value_20 !== $value_16 ? '1' : '0') . ($value_20 < $value_16 ? '1' : '0') . ($value_20 <= $value_16 ? '1' : '0') . ($value_20 > $value_16 ? '1' : '0') . ($value_20 >= $value_16 ? '1' : '0'), ' ';
if ($value_20 < $value_16 || $value_20 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_16 && $value_20 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_16; $other_value = !($value_20 === $value_16); echo $compared_value + $other_value, "\n";
echo '20 17 ', ($value_20 == $value_17 ? '1' : '0') . ($value_20 != $value_17 ? '1' : '0') . ($value_20 === $value_17 ? '1' : '0') . ($value_20 !== $value_17 ? '1' : '0') . ($value_20 < $value_17 ? '1' : '0') . ($value_20 <= $value_17 ? '1' : '0') . ($value_20 > $value_17 ? '1' : '0') . ($value_20 >= $value_17 ? '1' : '0'), ' ';
if ($value_20 < $value_17 || $value_20 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_17 && $value_20 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_17; $other_value = !($value_20 === $value_17); echo $compared_value + $other_value, "\n";
echo '20 18 ', ($value_20 == $value_18 ? '1' : '0') . ($value_20 != $value_18 ? '1' : '0') . ($value_20 === $value_18 ? '1' : '0') . ($value_20 !== $value_18 ? '1' : '0') . ($value_20 < $value_18 ? '1' : '0') . ($value_20 <= $value_18 ? '1' : '0') . ($value_20 > $value_18 ? '1' : '0') . ($value_20 >= $value_18 ? '1' : '0'), ' ';
if ($value_20 < $value_18 || $value_20 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_18 && $value_20 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_18; $other_value = !($value_20 === $value_18); echo $compared_value + $other_value, "\n";
echo '20 19 ', ($value_20 == $value_19 ? '1' : '0') . ($value_20 != $value_19 ? '1' : '0') . ($value_20 === $value_19 ? '1' : '0') . ($value_20 !== $value_19 ? '1' : '0') . ($value_20 < $value_19 ? '1' : '0') . ($value_20 <= $value_19 ? '1' : '0') . ($value_20 > $value_19 ? '1' : '0') . ($value_20 >= $value_19 ? '1' : '0'), ' ';
if ($value_20 < $value_19 || $value_20 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_19 && $value_20 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_19; $other_value = !($value_20 === $value_19); echo $compared_value + $other_value, "\n";
echo '20 20 ', ($value_20 == $value_20 ? '1' : '0') . ($value_20 != $value_20 ? '1' : '0') . ($value_20 === $value_20 ? '1' : '0') . ($value_20 !== $value_20 ? '1' : '0') . ($value_20 < $value_20 ? '1' : '0') . ($value_20 <= $value_20 ? '1' : '0') . ($value_20 > $value_20 ? '1' : '0') . ($value_20 >= $value_20 ? '1' : '0'), ' ';
if ($value_20 < $value_20 || $value_20 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_20 && $value_20 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_20; $other_value = !($value_20 === $value_20); echo $compared_value + $other_value, "\n";
echo '20 21 ', ($value_20 == $value_21 ? '1' : '0') . ($value_20 != $value_21 ? '1' : '0') . ($value_20 === $value_21 ? '1' : '0') . ($value_20 !== $value_21 ? '1' : '0') . ($value_20 < $value_21 ? '1' : '0') . ($value_20 <= $value_21 ? '1' : '0') . ($value_20 > $value_21 ? '1' : '0') . ($value_20 >= $value_21 ? '1' : '0'), ' ';
if ($value_20 < $value_21 || $value_20 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_21 && $value_20 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_21; $other_value = !($value_20 === $value_21); echo $compared_value + $other_value, "\n";
echo '20 22 ', ($value_20 == $value_22 ? '1' : '0') . ($value_20 != $value_22 ? '1' : '0') . ($value_20 === $value_22 ? '1' : '0') . ($value_20 !== $value_22 ? '1' : '0') . ($value_20 < $value_22 ? '1' : '0') . ($value_20 <= $value_22 ? '1' : '0') . ($value_20 > $value_22 ? '1' : '0') . ($value_20 >= $value_22 ? '1' : '0'), ' ';
if ($value_20 < $value_22 || $value_20 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_20 >= $value_22 && $value_20 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_20 <= $value_22; $other_value = !($value_20 === $value_22); echo $compared_value + $other_value, "\n";
echo '21 0 ', ($value_21 == $value_0 ? '1' : '0') . ($value_21 != $value_0 ? '1' : '0') . ($value_21 === $value_0 ? '1' : '0') . ($value_21 !== $value_0 ? '1' : '0') . ($value_21 < $value_0 ? '1' : '0') . ($value_21 <= $value_0 ? '1' : '0') . ($value_21 > $value_0 ? '1' : '0') . ($value_21 >= $value_0 ? '1' : '0'), ' ';
if ($value_21 < $value_0 || $value_21 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_0 && $value_21 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_0; $other_value = !($value_21 === $value_0); echo $compared_value + $other_value, "\n";
echo '21 1 ', ($value_21 == $value_1 ? '1' : '0') . ($value_21 != $value_1 ? '1' : '0') . ($value_21 === $value_1 ? '1' : '0') . ($value_21 !== $value_1 ? '1' : '0') . ($value_21 < $value_1 ? '1' : '0') . ($value_21 <= $value_1 ? '1' : '0') . ($value_21 > $value_1 ? '1' : '0') . ($value_21 >= $value_1 ? '1' : '0'), ' ';
if ($value_21 < $value_1 || $value_21 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_1 && $value_21 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_1; $other_value = !($value_21 === $value_1); echo $compared_value + $other_value, "\n";
echo '21 2 ', ($value_21 == $value_2 ? '1' : '0') . ($value_21 != $value_2 ? '1' : '0') . ($value_21 === $value_2 ? '1' : '0') . ($value_21 !== $value_2 ? '1' : '0') . ($value_21 < $value_2 ? '1' : '0') . ($value_21 <= $value_2 ? '1' : '0') . ($value_21 > $value_2 ? '1' : '0') . ($value_21 >= $value_2 ? '1' : '0'), ' ';
if ($value_21 < $value_2 || $value_21 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_2 && $value_21 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_2; $other_value = !($value_21 === $value_2); echo $compared_value + $other_value, "\n";
echo '21 3 ', ($value_21 == $value_3 ? '1' : '0') . ($value_21 != $value_3 ? '1' : '0') . ($value_21 === $value_3 ? '1' : '0') . ($value_21 !== $value_3 ? '1' : '0') . ($value_21 < $value_3 ? '1' : '0') . ($value_21 <= $value_3 ? '1' : '0') . ($value_21 > $value_3 ? '1' : '0') . ($value_21 >= $value_3 ? '1' : '0'), ' ';
if ($value_21 < $value_3 || $value_21 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_3 && $value_21 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_3; $other_value = !($value_21 === $value_3); echo $compared_value + $other_value, "\n";
echo '21 4 ', ($value_21 == $value_4 ? '1' : '0') . ($value_21 != $value_4 ? '1' : '0') . ($value_21 === $value_4 ? '1' : '0') . ($value_21 !== $value_4 ? '1' : '0') . ($value_21 < $value_4 ? '1' : '0') . ($value_21 <= $value_4 ? '1' : '0') . ($value_21 > $value_4 ? '1' : '0') . ($value_21 >= $value_4 ? '1' : '0'), ' ';
if ($value_21 < $value_4 || $value_21 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_4 && $value_21 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_4; $other_value = !($value_21 === $value_4); echo $compared_value + $other_value, "\n";
echo '21 5 ', ($value_21 == $value_5 ? '1' : '0') . ($value_21 != $value_5 ? '1' : '0') . ($value_21 === $value_5 ? '1' : '0') . ($value_21 !== $value_5 ? '1' : '0') . ($value_21 < $value_5 ? '1' : '0') . ($value_21 <= $value_5 ? '1' : '0') . ($value_21 > $value_5 ? '1' : '0') . ($value_21 >= $value_5 ? '1' : '0'), ' ';
if ($value_21 < $value_5 || $value_21 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_5 && $value_21 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_5; $other_value = !($value_21 === $value_5); echo $compared_value + $other_value, "\n";
echo '21 6 ', ($value_21 == $value_6 ? '1' : '0') . ($value_21 != $value_6 ? '1' : '0') . ($value_21 === $value_6 ? '1' : '0') . ($value_21 !== $value_6 ? '1' : '0') . ($value_21 < $value_6 ? '1' : '0') . ($value_21 <= $value_6 ? '1' : '0') . ($value_21 > $value_6 ? '1' : '0') . ($value_21 >= $value_6 ? '1' : '0'), ' ';
if ($value_21 < $value_6 || $value_21 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_6 && $value_21 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_6; $other_value = !($value_21 === $value_6); echo $compared_value + $other_value, "\n";
echo '21 7 ', ($value_21 == $value_7 ? '1' : '0') . ($value_21 != $value_7 ? '1' : '0') . ($value_21 === $value_7 ? '1' : '0') . ($value_21 !== $value_7 ? '1' : '0') . ($value_21 < $value_7 ? '1' : '0') . ($value_21 <= $value_7 ? '1' : '0') . ($value_21 > $value_7 ? '1' : '0') . ($value_21 >= $value_7 ? '1' : '0'), ' ';
if ($value_21 < $value_7 || $value_21 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_7 && $value_21 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_7; $other_value = !($value_21 === $value_7); echo $compared_value + $other_value, "\n";
echo '21 8 ', ($value_21 == $value_8 ? '1' : '0') . ($value_21 != $value_8 ? '1' : '0') . ($value_21 === $value_8 ? '1' : '0') . ($value_21 !== $value_8 ? '1' : '0') . ($value_21 < $value_8 ? '1' : '0') . ($value_21 <= $value_8 ? '1' : '0') . ($value_21 > $value_8 ? '1' : '0') . ($value_21 >= $value_8 ? '1' : '0'), ' ';
if ($value_21 < $value_8 || $value_21 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_8 && $value_21 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_8; $other_value = !($value_21 === $value_8); echo $compared_value + $other_value, "\n";
echo '21 9 ', ($value_21 == $value_9 ? '1' : '0') . ($value_21 != $value_9 ? '1' : '0') . ($value_21 === $value_9 ? '1' : '0') . ($value_21 !== $value_9 ? '1' : '0') . ($value_21 < $value_9 ? '1' : '0') . ($value_21 <= $value_9 ? '1' : '0') . ($value_21 > $value_9 ? '1' : '0') . ($value_21 >= $value_9 ? '1' : '0'), ' ';
if ($value_21 < $value_9 || $value_21 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_9 && $value_21 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_9; $other_value = !($value_21 === $value_9); echo $compared_value + $other_value, "\n";
echo '21 10 ', ($value_21 == $value_10 ? '1' : '0') . ($value_21 != $value_10 ? '1' : '0') . ($value_21 === $value_10 ? '1' : '0') . ($value_21 !== $value_10 ? '1' : '0') . ($value_21 < $value_10 ? '1' : '0') . ($value_21 <= $value_10 ? '1' : '0') . ($value_21 > $value_10 ? '1' : '0') . ($value_21 >= $value_10 ? '1' : '0'), ' ';
if ($value_21 < $value_10 || $value_21 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_10 && $value_21 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_10; $other_value = !($value_21 === $value_10); echo $compared_value + $other_value, "\n";
echo '21 11 ', ($value_21 == $value_11 ? '1' : '0') . ($value_21 != $value_11 ? '1' : '0') . ($value_21 === $value_11 ? '1' : '0') . ($value_21 !== $value_11 ? '1' : '0') . ($value_21 < $value_11 ? '1' : '0') . ($value_21 <= $value_11 ? '1' : '0') . ($value_21 > $value_11 ? '1' : '0') . ($value_21 >= $value_11 ? '1' : '0'), ' ';
if ($value_21 < $value_11 || $value_21 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_11 && $value_21 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_11; $other_value = !($value_21 === $value_11); echo $compared_value + $other_value, "\n";
echo '21 12 ', ($value_21 == $value_12 ? '1' : '0') . ($value_21 != $value_12 ? '1' : '0') . ($value_21 === $value_12 ? '1' : '0') . ($value_21 !== $value_12 ? '1' : '0') . ($value_21 < $value_12 ? '1' : '0') . ($value_21 <= $value_12 ? '1' : '0') . ($value_21 > $value_12 ? '1' : '0') . ($value_21 >= $value_12 ? '1' : '0'), ' ';
if ($value_21 < $value_12 || $value_21 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_12 && $value_21 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_12; $other_value = !($value_21 === $value_12); echo $compared_value + $other_value, "\n";
echo '21 13 ', ($value_21 == $value_13 ? '1' : '0') . ($value_21 != $value_13 ? '1' : '0') . ($value_21 === $value_13 ? '1' : '0') . ($value_21 !== $value_13 ? '1' : '0') . ($value_21 < $value_13 ? '1' : '0') . ($value_21 <= $value_13 ? '1' : '0') . ($value_21 > $value_13 ? '1' : '0') . ($value_21 >= $value_13 ? '1' : '0'), ' ';
if ($value_21 < $value_13 || $value_21 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_13 && $value_21 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_13; $other_value = !($value_21 === $value_13); echo $compared_value + $other_value, "\n";
echo '21 14 ', ($value_21 == $value_14 ? '1' : '0') . ($value_21 != $value_14 ? '1' : '0') . ($value_21 === $value_14 ? '1' : '0') . ($value_21 !== $value_14 ? '1' : '0') . ($value_21 < $value_14 ? '1' : '0') . ($value_21 <= $value_14 ? '1' : '0') . ($value_21 > $value_14 ? '1' : '0') . ($value_21 >= $value_14 ? '1' : '0'), ' ';
if ($value_21 < $value_14 || $value_21 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_14 && $value_21 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_14; $other_value = !($value_21 === $value_14); echo $compared_value + $other_value, "\n";
echo '21 15 ', ($value_21 == $value_15 ? '1' : '0') . ($value_21 != $value_15 ? '1' : '0') . ($value_21 === $value_15 ? '1' : '0') . ($value_21 !== $value_15 ? '1' : '0') . ($value_21 < $value_15 ? '1' : '0') . ($value_21 <= $value_15 ? '1' : '0') . ($value_21 > $value_15 ? '1' : '0') . ($value_21 >= $value_15 ? '1' : '0'), ' ';
if ($value_21 < $value_15 || $value_21 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_15 && $value_21 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_15; $other_value = !($value_21 === $value_15); echo $compared_value + $other_value, "\n";
echo '21 16 ', ($value_21 == $value_16 ? '1' : '0') . ($value_21 != $value_16 ? '1' : '0') . ($value_21 === $value_16 ? '1' : '0') . ($value_21 !== $value_16 ? '1' : '0') . ($value_21 < $value_16 ? '1' : '0') . ($value_21 <= $value_16 ? '1' : '0') . ($value_21 > $value_16 ? '1' : '0') . ($value_21 >= $value_16 ? '1' : '0'), ' ';
if ($value_21 < $value_16 || $value_21 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_16 && $value_21 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_16; $other_value = !($value_21 === $value_16); echo $compared_value + $other_value, "\n";
echo '21 17 ', ($value_21 == $value_17 ? '1' : '0') . ($value_21 != $value_17 ? '1' : '0') . ($value_21 === $value_17 ? '1' : '0') . ($value_21 !== $value_17 ? '1' : '0') . ($value_21 < $value_17 ? '1' : '0') . ($value_21 <= $value_17 ? '1' : '0') . ($value_21 > $value_17 ? '1' : '0') . ($value_21 >= $value_17 ? '1' : '0'), ' ';
if ($value_21 < $value_17 || $value_21 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_17 && $value_21 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_17; $other_value = !($value_21 === $value_17); echo $compared_value + $other_value, "\n";
echo '21 18 ', ($value_21 == $value_18 ? '1' : '0') . ($value_21 != $value_18 ? '1' : '0') . ($value_21 === $value_18 ? '1' : '0') . ($value_21 !== $value_18 ? '1' : '0') . ($value_21 < $value_18 ? '1' : '0') . ($value_21 <= $value_18 ? '1' : '0') . ($value_21 > $value_18 ? '1' : '0') . ($value_21 >= $value_18 ? '1' : '0'), ' ';
if ($value_21 < $value_18 || $value_21 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_18 && $value_21 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_18; $other_value = !($value_21 === $value_18); echo $compared_value + $other_value, "\n";
echo '21 19 ', ($value_21 == $value_19 ? '1' : '0') . ($value_21 != $value_19 ? '1' : '0') . ($value_21 === $value_19 ? '1' : '0') . ($value_21 !== $value_19 ? '1' : '0') . ($value_21 < $value_19 ? '1' : '0') . ($value_21 <= $value_19 ? '1' : '0') . ($value_21 > $value_19 ? '1' : '0') . ($value_21 >= $value_19 ? '1' : '0'), ' ';
if ($value_21 < $value_19 || $value_21 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_19 && $value_21 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_19; $other_value = !($value_21 === $value_19); echo $compared_value + $other_value, "\n";
echo '21 20 ', ($value_21 == $value_20 ? '1' : '0') . ($value_21 != $value_20 ? '1' : '0') . ($value_21 === $value_20 ? '1' : '0') . ($value_21 !== $value_20 ? '1' : '0') . ($value_21 < $value_20 ? '1' : '0') . ($value_21 <= $value_20 ? '1' : '0') . ($value_21 > $value_20 ? '1' : '0') . ($value_21 >= $value_20 ? '1' : '0'), ' ';
if ($value_21 < $value_20 || $value_21 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_20 && $value_21 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_20; $other_value = !($value_21 === $value_20); echo $compared_value + $other_value, "\n";
echo '21 21 ', ($value_21 == $value_21 ? '1' : '0') . ($value_21 != $value_21 ? '1' : '0') . ($value_21 === $value_21 ? '1' : '0') . ($value_21 !== $value_21 ? '1' : '0') . ($value_21 < $value_21 ? '1' : '0') . ($value_21 <= $value_21 ? '1' : '0') . ($value_21 > $value_21 ? '1' : '0') . ($value_21 >= $value_21 ? '1' : '0'), ' ';
if ($value_21 < $value_21 || $value_21 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_21 && $value_21 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_21; $other_value = !($value_21 === $value_21); echo $compared_value + $other_value, "\n";
echo '21 22 ', ($value_21 == $value_22 ? '1' : '0') . ($value_21 != $value_22 ? '1' : '0') . ($value_21 === $value_22 ? '1' : '0') . ($value_21 !== $value_22 ? '1' : '0') . ($value_21 < $value_22 ? '1' : '0') . ($value_21 <= $value_22 ? '1' : '0') . ($value_21 > $value_22 ? '1' : '0') . ($value_21 >= $value_22 ? '1' : '0'), ' ';
if ($value_21 < $value_22 || $value_21 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_21 >= $value_22 && $value_21 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_21 <= $value_22; $other_value = !($value_21 === $value_22); echo $compared_value + $other_value, "\n";
echo '22 0 ', ($value_22 == $value_0 ? '1' : '0') . ($value_22 != $value_0 ? '1' : '0') . ($value_22 === $value_0 ? '1' : '0') . ($value_22 !== $value_0 ? '1' : '0') . ($value_22 < $value_0 ? '1' : '0') . ($value_22 <= $value_0 ? '1' : '0') . ($value_22 > $value_0 ? '1' : '0') . ($value_22 >= $value_0 ? '1' : '0'), ' ';
if ($value_22 < $value_0 || $value_22 == $value_0) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_0 && $value_22 != $value_0) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_0; $other_value = !($value_22 === $value_0); echo $compared_value + $other_value, "\n";
echo '22 1 ', ($value_22 == $value_1 ? '1' : '0') . ($value_22 != $value_1 ? '1' : '0') . ($value_22 === $value_1 ? '1' : '0') . ($value_22 !== $value_1 ? '1' : '0') . ($value_22 < $value_1 ? '1' : '0') . ($value_22 <= $value_1 ? '1' : '0') . ($value_22 > $value_1 ? '1' : '0') . ($value_22 >= $value_1 ? '1' : '0'), ' ';
if ($value_22 < $value_1 || $value_22 == $value_1) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_1 && $value_22 != $value_1) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_1; $other_value = !($value_22 === $value_1); echo $compared_value + $other_value, "\n";
echo '22 2 ', ($value_22 == $value_2 ? '1' : '0') . ($value_22 != $value_2 ? '1' : '0') . ($value_22 === $value_2 ? '1' : '0') . ($value_22 !== $value_2 ? '1' : '0') . ($value_22 < $value_2 ? '1' : '0') . ($value_22 <= $value_2 ? '1' : '0') . ($value_22 > $value_2 ? '1' : '0') . ($value_22 >= $value_2 ? '1' : '0'), ' ';
if ($value_22 < $value_2 || $value_22 == $value_2) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_2 && $value_22 != $value_2) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_2; $other_value = !($value_22 === $value_2); echo $compared_value + $other_value, "\n";
echo '22 3 ', ($value_22 == $value_3 ? '1' : '0') . ($value_22 != $value_3 ? '1' : '0') . ($value_22 === $value_3 ? '1' : '0') . ($value_22 !== $value_3 ? '1' : '0') . ($value_22 < $value_3 ? '1' : '0') . ($value_22 <= $value_3 ? '1' : '0') . ($value_22 > $value_3 ? '1' : '0') . ($value_22 >= $value_3 ? '1' : '0'), ' ';
if ($value_22 < $value_3 || $value_22 == $value_3) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_3 && $value_22 != $value_3) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_3; $other_value = !($value_22 === $value_3); echo $compared_value + $other_value, "\n";
echo '22 4 ', ($value_22 == $value_4 ? '1' : '0') . ($value_22 != $value_4 ? '1' : '0') . ($value_22 === $value_4 ? '1' : '0') . ($value_22 !== $value_4 ? '1' : '0') . ($value_22 < $value_4 ? '1' : '0') . ($value_22 <= $value_4 ? '1' : '0') . ($value_22 > $value_4 ? '1' : '0') . ($value_22 >= $value_4 ? '1' : '0'), ' ';
if ($value_22 < $value_4 || $value_22 == $value_4) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_4 && $value_22 != $value_4) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_4; $other_value = !($value_22 === $value_4); echo $compared_value + $other_value, "\n";
echo '22 5 ', ($value_22 == $value_5 ? '1' : '0') . ($value_22 != $value_5 ? '1' : '0') . ($value_22 === $value_5 ? '1' : '0') . ($value_22 !== $value_5 ? '1' : '0') . ($value_22 < $value_5 ? '1' : '0') . ($value_22 <= $value_5 ? '1' : '0') . ($value_22 > $value_5 ? '1' : '0') . ($value_22 >= $value_5 ? '1' : '0'), ' ';
if ($value_22 < $value_5 || $value_22 == $value_5) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_5 && $value_22 != $value_5) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_5; $other_value = !($value_22 === $value_5); echo $compared_value + $other_value, "\n";
echo '22 6 ', ($value_22 == $value_6 ? '1' : '0') . ($value_22 != $value_6 ? '1' : '0') . ($value_22 === $value_6 ? '1' : '0') . ($value_22 !== $value_6 ? '1' : '0') . ($value_22 < $value_6 ? '1' : '0') . ($value_22 <= $value_6 ? '1' : '0') . ($value_22 > $value_6 ? '1' : '0') . ($value_22 >= $value_6 ? '1' : '0'), ' ';
if ($value_22 < $value_6 || $value_22 == $value_6) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_6 && $value_22 != $value_6) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_6; $other_value = !($value_22 === $value_6); echo $compared_value + $other_value, "\n";
echo '22 7 ', ($value_22 == $value_7 ? '1' : '0') . ($value_22 != $value_7 ? '1' : '0') . ($value_22 === $value_7 ? '1' : '0') . ($value_22 !== $value_7 ? '1' : '0') . ($value_22 < $value_7 ? '1' : '0') . ($value_22 <= $value_7 ? '1' : '0') . ($value_22 > $value_7 ? '1' : '0') . ($value_22 >= $value_7 ? '1' : '0'), ' ';
if ($value_22 < $value_7 || $value_22 == $value_7) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_7 && $value_22 != $value_7) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_7; $other_value = !($value_22 === $value_7); echo $compared_value + $other_value, "\n";
echo '22 8 ', ($value_22 == $value_8 ? '1' : '0') . ($value_22 != $value_8 ? '1' : '0') . ($value_22 === $value_8 ? '1' : '0') . ($value_22 !== $value_8 ? '1' : '0') . ($value_22 < $value_8 ? '1' : '0') . ($value_22 <= $value_8 ? '1' : '0') . ($value_22 > $value_8 ? '1' : '0') . ($value_22 >= $value_8 ? '1' : '0'), ' ';
if ($value_22 < $value_8 || $value_22 == $value_8) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_8 && $value_22 != $value_8) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_8; $other_value = !($value_22 === $value_8); echo $compared_value + $other_value, "\n";
echo '22 9 ', ($value_22 == $value_9 ? '1' : '0') . ($value_22 != $value_9 ? '1' : '0') . ($value_22 === $value_9 ? '1' : '0') . ($value_22 !== $value_9 ? '1' : '0') . ($value_22 < $value_9 ? '1' : '0') . ($value_22 <= $value_9 ? '1' : '0') . ($value_22 > $value_9 ? '1' : '0') . ($value_22 >= $value_9 ? '1' : '0'), ' ';
if ($value_22 < $value_9 || $value_22 == $value_9) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_9 && $value_22 != $value_9) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_9; $other_value = !($value_22 === $value_9); echo $compared_value + $other_value, "\n";
echo '22 10 ', ($value_22 == $value_10 ? '1' : '0') . ($value_22 != $value_10 ? '1' : '0') . ($value_22 === $value_10 ? '1' : '0') . ($value_22 !== $value_10 ? '1' : '0') . ($value_22 < $value_10 ? '1' : '0') . ($value_22 <= $value_10 ? '1' : '0') . ($value_22 > $value_10 ? '1' : '0') . ($value_22 >= $value_10 ? '1' : '0'), ' ';
if ($value_22 < $value_10 || $value_22 == $value_10) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_10 && $value_22 != $value_10) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_10; $other_value = !($value_22 === $value_10); echo $compared_value + $other_value, "\n";
echo '22 11 ', ($value_22 == $value_11 ? '1' : '0') . ($value_22 != $value_11 ? '1' : '0') . ($value_22 === $value_11 ? '1' : '0') . ($value_22 !== $value_11 ? '1' : '0') . ($value_22 < $value_11 ? '1' : '0') . ($value_22 <= $value_11 ? '1' : '0') . ($value_22 > $value_11 ? '1' : '0') . ($value_22 >= $value_11 ? '1' : '0'), ' ';
if ($value_22 < $value_11 || $value_22 == $value_11) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_11 && $value_22 != $value_11) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_11; $other_value = !($value_22 === $value_11); echo $compared_value + $other_value, "\n";
echo '22 12 ', ($value_22 == $value_12 ? '1' : '0') . ($value_22 != $value_12 ? '1' : '0') . ($value_22 === $value_12 ? '1' : '0') . ($value_22 !== $value_12 ? '1' : '0') . ($value_22 < $value_12 ? '1' : '0') . ($value_22 <= $value_12 ? '1' : '0') . ($value_22 > $value_12 ? '1' : '0') . ($value_22 >= $value_12 ? '1' : '0'), ' ';
if ($value_22 < $value_12 || $value_22 == $value_12) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_12 && $value_22 != $value_12) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_12; $other_value = !($value_22 === $value_12); echo $compared_value + $other_value, "\n";
echo '22 13 ', ($value_22 == $value_13 ? '1' : '0') . ($value_22 != $value_13 ? '1' : '0') . ($value_22 === $value_13 ? '1' : '0') . ($value_22 !== $value_13 ? '1' : '0') . ($value_22 < $value_13 ? '1' : '0') . ($value_22 <= $value_13 ? '1' : '0') . ($value_22 > $value_13 ? '1' : '0') . ($value_22 >= $value_13 ? '1' : '0'), ' ';
if ($value_22 < $value_13 || $value_22 == $value_13) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_13 && $value_22 != $value_13) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_13; $other_value = !($value_22 === $value_13); echo $compared_value + $other_value, "\n";
echo '22 14 ', ($value_22 == $value_14 ? '1' : '0') . ($value_22 != $value_14 ? '1' : '0') . ($value_22 === $value_14 ? '1' : '0') . ($value_22 !== $value_14 ? '1' : '0') . ($value_22 < $value_14 ? '1' : '0') . ($value_22 <= $value_14 ? '1' : '0') . ($value_22 > $value_14 ? '1' : '0') . ($value_22 >= $value_14 ? '1' : '0'), ' ';
if ($value_22 < $value_14 || $value_22 == $value_14) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_14 && $value_22 != $value_14) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_14; $other_value = !($value_22 === $value_14); echo $compared_value + $other_value, "\n";
echo '22 15 ', ($value_22 == $value_15 ? '1' : '0') . ($value_22 != $value_15 ? '1' : '0') . ($value_22 === $value_15 ? '1' : '0') . ($value_22 !== $value_15 ? '1' : '0') . ($value_22 < $value_15 ? '1' : '0') . ($value_22 <= $value_15 ? '1' : '0') . ($value_22 > $value_15 ? '1' : '0') . ($value_22 >= $value_15 ? '1' : '0'), ' ';
if ($value_22 < $value_15 || $value_22 == $value_15) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_15 && $value_22 != $value_15) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_15; $other_value = !($value_22 === $value_15); echo $compared_value + $other_value, "\n";
echo '22 16 ', ($value_22 == $value_16 ? '1' : '0') . ($value_22 != $value_16 ? '1' : '0') . ($value_22 === $value_16 ? '1' : '0') . ($value_22 !== $value_16 ? '1' : '0') . ($value_22 < $value_16 ? '1' : '0') . ($value_22 <= $value_16 ? '1' : '0') . ($value_22 > $value_16 ? '1' : '0') . ($value_22 >= $value_16 ? '1' : '0'), ' ';
if ($value_22 < $value_16 || $value_22 == $value_16) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_16 && $value_22 != $value_16) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_16; $other_value = !($value_22 === $value_16); echo $compared_value + $other_value, "\n";
echo '22 17 ', ($value_22 == $value_17 ? '1' : '0') . ($value_22 != $value_17 ? '1' : '0') . ($value_22 === $value_17 ? '1' : '0') . ($value_22 !== $value_17 ? '1' : '0') . ($value_22 < $value_17 ? '1' : '0') . ($value_22 <= $value_17 ? '1' : '0') . ($value_22 > $value_17 ? '1' : '0') . ($value_22 >= $value_17 ? '1' : '0'), ' ';
if ($value_22 < $value_17 || $value_22 == $value_17) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_17 && $value_22 != $value_17) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_17; $other_value = !($value_22 === $value_17); echo $compared_value + $other_value, "\n";
echo '22 18 ', ($value_22 == $value_18 ? '1' : '0') . ($value_22 != $value_18 ? '1' : '0') . ($value_22 === $value_18 ? '1' : '0') . ($value_22 !== $value_18 ? '1' : '0') . ($value_22 < $value_18 ? '1' : '0') . ($value_22 <= $value_18 ? '1' : '0') . ($value_22 > $value_18 ? '1' : '0') . ($value_22 >= $value_18 ? '1' : '0'), ' ';
if ($value_22 < $value_18 || $value_22 == $value_18) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_18 && $value_22 != $value_18) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_18; $other_value = !($value_22 === $value_18); echo $compared_value + $other_value, "\n";
echo '22 19 ', ($value_22 == $value_19 ? '1' : '0') . ($value_22 != $value_19 ? '1' : '0') . ($value_22 === $value_19 ? '1' : '0') . ($value_22 !== $value_19 ? '1' : '0') . ($value_22 < $value_19 ? '1' : '0') . ($value_22 <= $value_19 ? '1' : '0') . ($value_22 > $value_19 ? '1' : '0') . ($value_22 >= $value_19 ? '1' : '0'), ' ';
if ($value_22 < $value_19 || $value_22 == $value_19) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_19 && $value_22 != $value_19) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_19; $other_value = !($value_22 === $value_19); echo $compared_value + $other_value, "\n";
echo '22 20 ', ($value_22 == $value_20 ? '1' : '0') . ($value_22 != $value_20 ? '1' : '0') . ($value_22 === $value_20 ? '1' : '0') . ($value_22 !== $value_20 ? '1' : '0') . ($value_22 < $value_20 ? '1' : '0') . ($value_22 <= $value_20 ? '1' : '0') . ($value_22 > $value_20 ? '1' : '0') . ($value_22 >= $value_20 ? '1' : '0'), ' ';
if ($value_22 < $value_20 || $value_22 == $value_20) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_20 && $value_22 != $value_20) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_20; $other_value = !($value_22 === $value_20); echo $compared_value + $other_value, "\n";
echo '22 21 ', ($value_22 == $value_21 ? '1' : '0') . ($value_22 != $value_21 ? '1' : '0') . ($value_22 === $value_21 ? '1' : '0') . ($value_22 !== $value_21 ? '1' : '0') . ($value_22 < $value_21 ? '1' : '0') . ($value_22 <= $value_21 ? '1' : '0') . ($value_22 > $value_21 ? '1' : '0') . ($value_22 >= $value_21 ? '1' : '0'), ' ';
if ($value_22 < $value_21 || $value_22 == $value_21) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_21 && $value_22 != $value_21) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_21; $other_value = !($value_22 === $value_21); echo $compared_value + $other_value, "\n";
echo '22 22 ', ($value_22 == $value_22 ? '1' : '0') . ($value_22 != $value_22 ? '1' : '0') . ($value_22 === $value_22 ? '1' : '0') . ($value_22 !== $value_22 ? '1' : '0') . ($value_22 < $value_22 ? '1' : '0') . ($value_22 <= $value_22 ? '1' : '0') . ($value_22 > $value_22 ? '1' : '0') . ($value_22 >= $value_22 ? '1' : '0'), ' ';
if ($value_22 < $value_22 || $value_22 == $value_22) { echo 'a'; } else { echo 'b'; }
if ($value_22 >= $value_22 && $value_22 != $value_22) { echo 'c'; } else { echo 'd'; }
$compared_value = $value_22 <= $value_22; $other_value = !($value_22 === $value_22); echo $compared_value + $other_value, "\n";
$copied_value = true; $not_value = !$value_0; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_1; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_2; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_3; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_4; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_5; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_6; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_7; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_8; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_9; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_10; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_11; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_12; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_13; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_14; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_15; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_16; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_17; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_18; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_19; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_20; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_21; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
$copied_value = true; $not_value = !$value_22; echo $not_value ? 'y' : 'n', ' ', $copied_value + $not_value, "\n";
