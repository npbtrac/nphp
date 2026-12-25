<?php
// A function with more than 16 variables has its frame cleared in a loop,
// four cells a turn: a variable a call does not set has no value, whatever
// the call before left there, for every count of variables.
function fill_frame_15($fill_step)
{
    if ($fill_step > 0) {
        $value_15_0 = $fill_step + 0;
        $value_15_1 = $fill_step + 1;
        $value_15_2 = $fill_step + 2;
        $value_15_3 = $fill_step + 3;
        $value_15_4 = $fill_step + 4;
        $value_15_5 = $fill_step + 5;
        $value_15_6 = $fill_step + 6;
        $value_15_7 = $fill_step + 7;
        $value_15_8 = $fill_step + 8;
        $value_15_9 = $fill_step + 9;
        $value_15_10 = $fill_step + 10;
        $value_15_11 = $fill_step + 11;
        $value_15_12 = $fill_step + 12;
        $value_15_13 = $fill_step + 13;
        $value_15_14 = $fill_step + 14;
    }
    $frame_total = 0;
    $frame_total += isset($value_15_0) ? $value_15_0 : -1;
    $frame_total += isset($value_15_1) ? $value_15_1 : -1;
    $frame_total += isset($value_15_2) ? $value_15_2 : -1;
    $frame_total += isset($value_15_3) ? $value_15_3 : -1;
    $frame_total += isset($value_15_4) ? $value_15_4 : -1;
    $frame_total += isset($value_15_5) ? $value_15_5 : -1;
    $frame_total += isset($value_15_6) ? $value_15_6 : -1;
    $frame_total += isset($value_15_7) ? $value_15_7 : -1;
    $frame_total += isset($value_15_8) ? $value_15_8 : -1;
    $frame_total += isset($value_15_9) ? $value_15_9 : -1;
    $frame_total += isset($value_15_10) ? $value_15_10 : -1;
    $frame_total += isset($value_15_11) ? $value_15_11 : -1;
    $frame_total += isset($value_15_12) ? $value_15_12 : -1;
    $frame_total += isset($value_15_13) ? $value_15_13 : -1;
    $frame_total += isset($value_15_14) ? $value_15_14 : -1;
    if ($fill_step > 0 && $fill_step < 3) {
        $frame_total += fill_frame_15($fill_step - 1) + fill_frame_15(0);
    }
    return $frame_total;
}
echo fill_frame_15(2), " ", fill_frame_15(0), " ", fill_frame_15(1), "\n";
function fill_frame_16($fill_step)
{
    if ($fill_step > 0) {
        $value_16_0 = $fill_step + 0;
        $value_16_1 = $fill_step + 1;
        $value_16_2 = $fill_step + 2;
        $value_16_3 = $fill_step + 3;
        $value_16_4 = $fill_step + 4;
        $value_16_5 = $fill_step + 5;
        $value_16_6 = $fill_step + 6;
        $value_16_7 = $fill_step + 7;
        $value_16_8 = $fill_step + 8;
        $value_16_9 = $fill_step + 9;
        $value_16_10 = $fill_step + 10;
        $value_16_11 = $fill_step + 11;
        $value_16_12 = $fill_step + 12;
        $value_16_13 = $fill_step + 13;
        $value_16_14 = $fill_step + 14;
        $value_16_15 = $fill_step + 15;
    }
    $frame_total = 0;
    $frame_total += isset($value_16_0) ? $value_16_0 : -1;
    $frame_total += isset($value_16_1) ? $value_16_1 : -1;
    $frame_total += isset($value_16_2) ? $value_16_2 : -1;
    $frame_total += isset($value_16_3) ? $value_16_3 : -1;
    $frame_total += isset($value_16_4) ? $value_16_4 : -1;
    $frame_total += isset($value_16_5) ? $value_16_5 : -1;
    $frame_total += isset($value_16_6) ? $value_16_6 : -1;
    $frame_total += isset($value_16_7) ? $value_16_7 : -1;
    $frame_total += isset($value_16_8) ? $value_16_8 : -1;
    $frame_total += isset($value_16_9) ? $value_16_9 : -1;
    $frame_total += isset($value_16_10) ? $value_16_10 : -1;
    $frame_total += isset($value_16_11) ? $value_16_11 : -1;
    $frame_total += isset($value_16_12) ? $value_16_12 : -1;
    $frame_total += isset($value_16_13) ? $value_16_13 : -1;
    $frame_total += isset($value_16_14) ? $value_16_14 : -1;
    $frame_total += isset($value_16_15) ? $value_16_15 : -1;
    if ($fill_step > 0 && $fill_step < 3) {
        $frame_total += fill_frame_16($fill_step - 1) + fill_frame_16(0);
    }
    return $frame_total;
}
echo fill_frame_16(2), " ", fill_frame_16(0), " ", fill_frame_16(1), "\n";
function fill_frame_17($fill_step)
{
    if ($fill_step > 0) {
        $value_17_0 = $fill_step + 0;
        $value_17_1 = $fill_step + 1;
        $value_17_2 = $fill_step + 2;
        $value_17_3 = $fill_step + 3;
        $value_17_4 = $fill_step + 4;
        $value_17_5 = $fill_step + 5;
        $value_17_6 = $fill_step + 6;
        $value_17_7 = $fill_step + 7;
        $value_17_8 = $fill_step + 8;
        $value_17_9 = $fill_step + 9;
        $value_17_10 = $fill_step + 10;
        $value_17_11 = $fill_step + 11;
        $value_17_12 = $fill_step + 12;
        $value_17_13 = $fill_step + 13;
        $value_17_14 = $fill_step + 14;
        $value_17_15 = $fill_step + 15;
        $value_17_16 = $fill_step + 16;
    }
    $frame_total = 0;
    $frame_total += isset($value_17_0) ? $value_17_0 : -1;
    $frame_total += isset($value_17_1) ? $value_17_1 : -1;
    $frame_total += isset($value_17_2) ? $value_17_2 : -1;
    $frame_total += isset($value_17_3) ? $value_17_3 : -1;
    $frame_total += isset($value_17_4) ? $value_17_4 : -1;
    $frame_total += isset($value_17_5) ? $value_17_5 : -1;
    $frame_total += isset($value_17_6) ? $value_17_6 : -1;
    $frame_total += isset($value_17_7) ? $value_17_7 : -1;
    $frame_total += isset($value_17_8) ? $value_17_8 : -1;
    $frame_total += isset($value_17_9) ? $value_17_9 : -1;
    $frame_total += isset($value_17_10) ? $value_17_10 : -1;
    $frame_total += isset($value_17_11) ? $value_17_11 : -1;
    $frame_total += isset($value_17_12) ? $value_17_12 : -1;
    $frame_total += isset($value_17_13) ? $value_17_13 : -1;
    $frame_total += isset($value_17_14) ? $value_17_14 : -1;
    $frame_total += isset($value_17_15) ? $value_17_15 : -1;
    $frame_total += isset($value_17_16) ? $value_17_16 : -1;
    if ($fill_step > 0 && $fill_step < 3) {
        $frame_total += fill_frame_17($fill_step - 1) + fill_frame_17(0);
    }
    return $frame_total;
}
echo fill_frame_17(2), " ", fill_frame_17(0), " ", fill_frame_17(1), "\n";
function fill_frame_18($fill_step)
{
    if ($fill_step > 0) {
        $value_18_0 = $fill_step + 0;
        $value_18_1 = $fill_step + 1;
        $value_18_2 = $fill_step + 2;
        $value_18_3 = $fill_step + 3;
        $value_18_4 = $fill_step + 4;
        $value_18_5 = $fill_step + 5;
        $value_18_6 = $fill_step + 6;
        $value_18_7 = $fill_step + 7;
        $value_18_8 = $fill_step + 8;
        $value_18_9 = $fill_step + 9;
        $value_18_10 = $fill_step + 10;
        $value_18_11 = $fill_step + 11;
        $value_18_12 = $fill_step + 12;
        $value_18_13 = $fill_step + 13;
        $value_18_14 = $fill_step + 14;
        $value_18_15 = $fill_step + 15;
        $value_18_16 = $fill_step + 16;
        $value_18_17 = $fill_step + 17;
    }
    $frame_total = 0;
    $frame_total += isset($value_18_0) ? $value_18_0 : -1;
    $frame_total += isset($value_18_1) ? $value_18_1 : -1;
    $frame_total += isset($value_18_2) ? $value_18_2 : -1;
    $frame_total += isset($value_18_3) ? $value_18_3 : -1;
    $frame_total += isset($value_18_4) ? $value_18_4 : -1;
    $frame_total += isset($value_18_5) ? $value_18_5 : -1;
    $frame_total += isset($value_18_6) ? $value_18_6 : -1;
    $frame_total += isset($value_18_7) ? $value_18_7 : -1;
    $frame_total += isset($value_18_8) ? $value_18_8 : -1;
    $frame_total += isset($value_18_9) ? $value_18_9 : -1;
    $frame_total += isset($value_18_10) ? $value_18_10 : -1;
    $frame_total += isset($value_18_11) ? $value_18_11 : -1;
    $frame_total += isset($value_18_12) ? $value_18_12 : -1;
    $frame_total += isset($value_18_13) ? $value_18_13 : -1;
    $frame_total += isset($value_18_14) ? $value_18_14 : -1;
    $frame_total += isset($value_18_15) ? $value_18_15 : -1;
    $frame_total += isset($value_18_16) ? $value_18_16 : -1;
    $frame_total += isset($value_18_17) ? $value_18_17 : -1;
    if ($fill_step > 0 && $fill_step < 3) {
        $frame_total += fill_frame_18($fill_step - 1) + fill_frame_18(0);
    }
    return $frame_total;
}
echo fill_frame_18(2), " ", fill_frame_18(0), " ", fill_frame_18(1), "\n";
function fill_frame_19($fill_step)
{
    if ($fill_step > 0) {
        $value_19_0 = $fill_step + 0;
        $value_19_1 = $fill_step + 1;
        $value_19_2 = $fill_step + 2;
        $value_19_3 = $fill_step + 3;
        $value_19_4 = $fill_step + 4;
        $value_19_5 = $fill_step + 5;
        $value_19_6 = $fill_step + 6;
        $value_19_7 = $fill_step + 7;
        $value_19_8 = $fill_step + 8;
        $value_19_9 = $fill_step + 9;
        $value_19_10 = $fill_step + 10;
        $value_19_11 = $fill_step + 11;
        $value_19_12 = $fill_step + 12;
        $value_19_13 = $fill_step + 13;
        $value_19_14 = $fill_step + 14;
        $value_19_15 = $fill_step + 15;
        $value_19_16 = $fill_step + 16;
        $value_19_17 = $fill_step + 17;
        $value_19_18 = $fill_step + 18;
    }
    $frame_total = 0;
    $frame_total += isset($value_19_0) ? $value_19_0 : -1;
    $frame_total += isset($value_19_1) ? $value_19_1 : -1;
    $frame_total += isset($value_19_2) ? $value_19_2 : -1;
    $frame_total += isset($value_19_3) ? $value_19_3 : -1;
    $frame_total += isset($value_19_4) ? $value_19_4 : -1;
    $frame_total += isset($value_19_5) ? $value_19_5 : -1;
    $frame_total += isset($value_19_6) ? $value_19_6 : -1;
    $frame_total += isset($value_19_7) ? $value_19_7 : -1;
    $frame_total += isset($value_19_8) ? $value_19_8 : -1;
    $frame_total += isset($value_19_9) ? $value_19_9 : -1;
    $frame_total += isset($value_19_10) ? $value_19_10 : -1;
    $frame_total += isset($value_19_11) ? $value_19_11 : -1;
    $frame_total += isset($value_19_12) ? $value_19_12 : -1;
    $frame_total += isset($value_19_13) ? $value_19_13 : -1;
    $frame_total += isset($value_19_14) ? $value_19_14 : -1;
    $frame_total += isset($value_19_15) ? $value_19_15 : -1;
    $frame_total += isset($value_19_16) ? $value_19_16 : -1;
    $frame_total += isset($value_19_17) ? $value_19_17 : -1;
    $frame_total += isset($value_19_18) ? $value_19_18 : -1;
    if ($fill_step > 0 && $fill_step < 3) {
        $frame_total += fill_frame_19($fill_step - 1) + fill_frame_19(0);
    }
    return $frame_total;
}
echo fill_frame_19(2), " ", fill_frame_19(0), " ", fill_frame_19(1), "\n";
function fill_frame_20($fill_step)
{
    if ($fill_step > 0) {
        $value_20_0 = $fill_step + 0;
        $value_20_1 = $fill_step + 1;
        $value_20_2 = $fill_step + 2;
        $value_20_3 = $fill_step + 3;
        $value_20_4 = $fill_step + 4;
        $value_20_5 = $fill_step + 5;
        $value_20_6 = $fill_step + 6;
        $value_20_7 = $fill_step + 7;
        $value_20_8 = $fill_step + 8;
        $value_20_9 = $fill_step + 9;
        $value_20_10 = $fill_step + 10;
        $value_20_11 = $fill_step + 11;
        $value_20_12 = $fill_step + 12;
        $value_20_13 = $fill_step + 13;
        $value_20_14 = $fill_step + 14;
        $value_20_15 = $fill_step + 15;
        $value_20_16 = $fill_step + 16;
        $value_20_17 = $fill_step + 17;
        $value_20_18 = $fill_step + 18;
        $value_20_19 = $fill_step + 19;
    }
    $frame_total = 0;
    $frame_total += isset($value_20_0) ? $value_20_0 : -1;
    $frame_total += isset($value_20_1) ? $value_20_1 : -1;
    $frame_total += isset($value_20_2) ? $value_20_2 : -1;
    $frame_total += isset($value_20_3) ? $value_20_3 : -1;
    $frame_total += isset($value_20_4) ? $value_20_4 : -1;
    $frame_total += isset($value_20_5) ? $value_20_5 : -1;
    $frame_total += isset($value_20_6) ? $value_20_6 : -1;
    $frame_total += isset($value_20_7) ? $value_20_7 : -1;
    $frame_total += isset($value_20_8) ? $value_20_8 : -1;
    $frame_total += isset($value_20_9) ? $value_20_9 : -1;
    $frame_total += isset($value_20_10) ? $value_20_10 : -1;
    $frame_total += isset($value_20_11) ? $value_20_11 : -1;
    $frame_total += isset($value_20_12) ? $value_20_12 : -1;
    $frame_total += isset($value_20_13) ? $value_20_13 : -1;
    $frame_total += isset($value_20_14) ? $value_20_14 : -1;
    $frame_total += isset($value_20_15) ? $value_20_15 : -1;
    $frame_total += isset($value_20_16) ? $value_20_16 : -1;
    $frame_total += isset($value_20_17) ? $value_20_17 : -1;
    $frame_total += isset($value_20_18) ? $value_20_18 : -1;
    $frame_total += isset($value_20_19) ? $value_20_19 : -1;
    if ($fill_step > 0 && $fill_step < 3) {
        $frame_total += fill_frame_20($fill_step - 1) + fill_frame_20(0);
    }
    return $frame_total;
}
echo fill_frame_20(2), " ", fill_frame_20(0), " ", fill_frame_20(1), "\n";
function fill_frame_21($fill_step)
{
    if ($fill_step > 0) {
        $value_21_0 = $fill_step + 0;
        $value_21_1 = $fill_step + 1;
        $value_21_2 = $fill_step + 2;
        $value_21_3 = $fill_step + 3;
        $value_21_4 = $fill_step + 4;
        $value_21_5 = $fill_step + 5;
        $value_21_6 = $fill_step + 6;
        $value_21_7 = $fill_step + 7;
        $value_21_8 = $fill_step + 8;
        $value_21_9 = $fill_step + 9;
        $value_21_10 = $fill_step + 10;
        $value_21_11 = $fill_step + 11;
        $value_21_12 = $fill_step + 12;
        $value_21_13 = $fill_step + 13;
        $value_21_14 = $fill_step + 14;
        $value_21_15 = $fill_step + 15;
        $value_21_16 = $fill_step + 16;
        $value_21_17 = $fill_step + 17;
        $value_21_18 = $fill_step + 18;
        $value_21_19 = $fill_step + 19;
        $value_21_20 = $fill_step + 20;
    }
    $frame_total = 0;
    $frame_total += isset($value_21_0) ? $value_21_0 : -1;
    $frame_total += isset($value_21_1) ? $value_21_1 : -1;
    $frame_total += isset($value_21_2) ? $value_21_2 : -1;
    $frame_total += isset($value_21_3) ? $value_21_3 : -1;
    $frame_total += isset($value_21_4) ? $value_21_4 : -1;
    $frame_total += isset($value_21_5) ? $value_21_5 : -1;
    $frame_total += isset($value_21_6) ? $value_21_6 : -1;
    $frame_total += isset($value_21_7) ? $value_21_7 : -1;
    $frame_total += isset($value_21_8) ? $value_21_8 : -1;
    $frame_total += isset($value_21_9) ? $value_21_9 : -1;
    $frame_total += isset($value_21_10) ? $value_21_10 : -1;
    $frame_total += isset($value_21_11) ? $value_21_11 : -1;
    $frame_total += isset($value_21_12) ? $value_21_12 : -1;
    $frame_total += isset($value_21_13) ? $value_21_13 : -1;
    $frame_total += isset($value_21_14) ? $value_21_14 : -1;
    $frame_total += isset($value_21_15) ? $value_21_15 : -1;
    $frame_total += isset($value_21_16) ? $value_21_16 : -1;
    $frame_total += isset($value_21_17) ? $value_21_17 : -1;
    $frame_total += isset($value_21_18) ? $value_21_18 : -1;
    $frame_total += isset($value_21_19) ? $value_21_19 : -1;
    $frame_total += isset($value_21_20) ? $value_21_20 : -1;
    if ($fill_step > 0 && $fill_step < 3) {
        $frame_total += fill_frame_21($fill_step - 1) + fill_frame_21(0);
    }
    return $frame_total;
}
echo fill_frame_21(2), " ", fill_frame_21(0), " ", fill_frame_21(1), "\n";
function fill_frame_33($fill_step)
{
    if ($fill_step > 0) {
        $value_33_0 = $fill_step + 0;
        $value_33_1 = $fill_step + 1;
        $value_33_2 = $fill_step + 2;
        $value_33_3 = $fill_step + 3;
        $value_33_4 = $fill_step + 4;
        $value_33_5 = $fill_step + 5;
        $value_33_6 = $fill_step + 6;
        $value_33_7 = $fill_step + 7;
        $value_33_8 = $fill_step + 8;
        $value_33_9 = $fill_step + 9;
        $value_33_10 = $fill_step + 10;
        $value_33_11 = $fill_step + 11;
        $value_33_12 = $fill_step + 12;
        $value_33_13 = $fill_step + 13;
        $value_33_14 = $fill_step + 14;
        $value_33_15 = $fill_step + 15;
        $value_33_16 = $fill_step + 16;
        $value_33_17 = $fill_step + 17;
        $value_33_18 = $fill_step + 18;
        $value_33_19 = $fill_step + 19;
        $value_33_20 = $fill_step + 20;
        $value_33_21 = $fill_step + 21;
        $value_33_22 = $fill_step + 22;
        $value_33_23 = $fill_step + 23;
        $value_33_24 = $fill_step + 24;
        $value_33_25 = $fill_step + 25;
        $value_33_26 = $fill_step + 26;
        $value_33_27 = $fill_step + 27;
        $value_33_28 = $fill_step + 28;
        $value_33_29 = $fill_step + 29;
        $value_33_30 = $fill_step + 30;
        $value_33_31 = $fill_step + 31;
        $value_33_32 = $fill_step + 32;
    }
    $frame_total = 0;
    $frame_total += isset($value_33_0) ? $value_33_0 : -1;
    $frame_total += isset($value_33_1) ? $value_33_1 : -1;
    $frame_total += isset($value_33_2) ? $value_33_2 : -1;
    $frame_total += isset($value_33_3) ? $value_33_3 : -1;
    $frame_total += isset($value_33_4) ? $value_33_4 : -1;
    $frame_total += isset($value_33_5) ? $value_33_5 : -1;
    $frame_total += isset($value_33_6) ? $value_33_6 : -1;
    $frame_total += isset($value_33_7) ? $value_33_7 : -1;
    $frame_total += isset($value_33_8) ? $value_33_8 : -1;
    $frame_total += isset($value_33_9) ? $value_33_9 : -1;
    $frame_total += isset($value_33_10) ? $value_33_10 : -1;
    $frame_total += isset($value_33_11) ? $value_33_11 : -1;
    $frame_total += isset($value_33_12) ? $value_33_12 : -1;
    $frame_total += isset($value_33_13) ? $value_33_13 : -1;
    $frame_total += isset($value_33_14) ? $value_33_14 : -1;
    $frame_total += isset($value_33_15) ? $value_33_15 : -1;
    $frame_total += isset($value_33_16) ? $value_33_16 : -1;
    $frame_total += isset($value_33_17) ? $value_33_17 : -1;
    $frame_total += isset($value_33_18) ? $value_33_18 : -1;
    $frame_total += isset($value_33_19) ? $value_33_19 : -1;
    $frame_total += isset($value_33_20) ? $value_33_20 : -1;
    $frame_total += isset($value_33_21) ? $value_33_21 : -1;
    $frame_total += isset($value_33_22) ? $value_33_22 : -1;
    $frame_total += isset($value_33_23) ? $value_33_23 : -1;
    $frame_total += isset($value_33_24) ? $value_33_24 : -1;
    $frame_total += isset($value_33_25) ? $value_33_25 : -1;
    $frame_total += isset($value_33_26) ? $value_33_26 : -1;
    $frame_total += isset($value_33_27) ? $value_33_27 : -1;
    $frame_total += isset($value_33_28) ? $value_33_28 : -1;
    $frame_total += isset($value_33_29) ? $value_33_29 : -1;
    $frame_total += isset($value_33_30) ? $value_33_30 : -1;
    $frame_total += isset($value_33_31) ? $value_33_31 : -1;
    $frame_total += isset($value_33_32) ? $value_33_32 : -1;
    if ($fill_step > 0 && $fill_step < 3) {
        $frame_total += fill_frame_33($fill_step - 1) + fill_frame_33(0);
    }
    return $frame_total;
}
echo fill_frame_33(2), " ", fill_frame_33(0), " ", fill_frame_33(1), "\n";
function fill_frame_40($fill_step)
{
    if ($fill_step > 0) {
        $value_40_0 = $fill_step + 0;
        $value_40_1 = $fill_step + 1;
        $value_40_2 = $fill_step + 2;
        $value_40_3 = $fill_step + 3;
        $value_40_4 = $fill_step + 4;
        $value_40_5 = $fill_step + 5;
        $value_40_6 = $fill_step + 6;
        $value_40_7 = $fill_step + 7;
        $value_40_8 = $fill_step + 8;
        $value_40_9 = $fill_step + 9;
        $value_40_10 = $fill_step + 10;
        $value_40_11 = $fill_step + 11;
        $value_40_12 = $fill_step + 12;
        $value_40_13 = $fill_step + 13;
        $value_40_14 = $fill_step + 14;
        $value_40_15 = $fill_step + 15;
        $value_40_16 = $fill_step + 16;
        $value_40_17 = $fill_step + 17;
        $value_40_18 = $fill_step + 18;
        $value_40_19 = $fill_step + 19;
        $value_40_20 = $fill_step + 20;
        $value_40_21 = $fill_step + 21;
        $value_40_22 = $fill_step + 22;
        $value_40_23 = $fill_step + 23;
        $value_40_24 = $fill_step + 24;
        $value_40_25 = $fill_step + 25;
        $value_40_26 = $fill_step + 26;
        $value_40_27 = $fill_step + 27;
        $value_40_28 = $fill_step + 28;
        $value_40_29 = $fill_step + 29;
        $value_40_30 = $fill_step + 30;
        $value_40_31 = $fill_step + 31;
        $value_40_32 = $fill_step + 32;
        $value_40_33 = $fill_step + 33;
        $value_40_34 = $fill_step + 34;
        $value_40_35 = $fill_step + 35;
        $value_40_36 = $fill_step + 36;
        $value_40_37 = $fill_step + 37;
        $value_40_38 = $fill_step + 38;
        $value_40_39 = $fill_step + 39;
    }
    $frame_total = 0;
    $frame_total += isset($value_40_0) ? $value_40_0 : -1;
    $frame_total += isset($value_40_1) ? $value_40_1 : -1;
    $frame_total += isset($value_40_2) ? $value_40_2 : -1;
    $frame_total += isset($value_40_3) ? $value_40_3 : -1;
    $frame_total += isset($value_40_4) ? $value_40_4 : -1;
    $frame_total += isset($value_40_5) ? $value_40_5 : -1;
    $frame_total += isset($value_40_6) ? $value_40_6 : -1;
    $frame_total += isset($value_40_7) ? $value_40_7 : -1;
    $frame_total += isset($value_40_8) ? $value_40_8 : -1;
    $frame_total += isset($value_40_9) ? $value_40_9 : -1;
    $frame_total += isset($value_40_10) ? $value_40_10 : -1;
    $frame_total += isset($value_40_11) ? $value_40_11 : -1;
    $frame_total += isset($value_40_12) ? $value_40_12 : -1;
    $frame_total += isset($value_40_13) ? $value_40_13 : -1;
    $frame_total += isset($value_40_14) ? $value_40_14 : -1;
    $frame_total += isset($value_40_15) ? $value_40_15 : -1;
    $frame_total += isset($value_40_16) ? $value_40_16 : -1;
    $frame_total += isset($value_40_17) ? $value_40_17 : -1;
    $frame_total += isset($value_40_18) ? $value_40_18 : -1;
    $frame_total += isset($value_40_19) ? $value_40_19 : -1;
    $frame_total += isset($value_40_20) ? $value_40_20 : -1;
    $frame_total += isset($value_40_21) ? $value_40_21 : -1;
    $frame_total += isset($value_40_22) ? $value_40_22 : -1;
    $frame_total += isset($value_40_23) ? $value_40_23 : -1;
    $frame_total += isset($value_40_24) ? $value_40_24 : -1;
    $frame_total += isset($value_40_25) ? $value_40_25 : -1;
    $frame_total += isset($value_40_26) ? $value_40_26 : -1;
    $frame_total += isset($value_40_27) ? $value_40_27 : -1;
    $frame_total += isset($value_40_28) ? $value_40_28 : -1;
    $frame_total += isset($value_40_29) ? $value_40_29 : -1;
    $frame_total += isset($value_40_30) ? $value_40_30 : -1;
    $frame_total += isset($value_40_31) ? $value_40_31 : -1;
    $frame_total += isset($value_40_32) ? $value_40_32 : -1;
    $frame_total += isset($value_40_33) ? $value_40_33 : -1;
    $frame_total += isset($value_40_34) ? $value_40_34 : -1;
    $frame_total += isset($value_40_35) ? $value_40_35 : -1;
    $frame_total += isset($value_40_36) ? $value_40_36 : -1;
    $frame_total += isset($value_40_37) ? $value_40_37 : -1;
    $frame_total += isset($value_40_38) ? $value_40_38 : -1;
    $frame_total += isset($value_40_39) ? $value_40_39 : -1;
    if ($fill_step > 0 && $fill_step < 3) {
        $frame_total += fill_frame_40($fill_step - 1) + fill_frame_40(0);
    }
    return $frame_total;
}
echo fill_frame_40(2), " ", fill_frame_40(0), " ", fill_frame_40(1), "\n";
function read_unset_frame($read_step)
{
    $kept_0_text = $read_step > 0 ? "kept " . $read_step . "-0" : null;
    $kept_1_text = $read_step > 0 ? "kept " . $read_step . "-1" : null;
    $kept_2_text = $read_step > 0 ? "kept " . $read_step . "-2" : null;
    $kept_3_text = $read_step > 0 ? "kept " . $read_step . "-3" : null;
    $kept_4_text = $read_step > 0 ? "kept " . $read_step . "-4" : null;
    $kept_5_text = $read_step > 0 ? "kept " . $read_step . "-5" : null;
    $kept_6_text = $read_step > 0 ? "kept " . $read_step . "-6" : null;
    $kept_7_text = $read_step > 0 ? "kept " . $read_step . "-7" : null;
    $kept_8_text = $read_step > 0 ? "kept " . $read_step . "-8" : null;
    $kept_9_text = $read_step > 0 ? "kept " . $read_step . "-9" : null;
    $kept_10_text = $read_step > 0 ? "kept " . $read_step . "-10" : null;
    $kept_11_text = $read_step > 0 ? "kept " . $read_step . "-11" : null;
    $kept_12_text = $read_step > 0 ? "kept " . $read_step . "-12" : null;
    $kept_13_text = $read_step > 0 ? "kept " . $read_step . "-13" : null;
    $kept_14_text = $read_step > 0 ? "kept " . $read_step . "-14" : null;
    $kept_15_text = $read_step > 0 ? "kept " . $read_step . "-15" : null;
    $kept_16_text = $read_step > 0 ? "kept " . $read_step . "-16" : null;
    $kept_17_text = $read_step > 0 ? "kept " . $read_step . "-17" : null;
    if ($read_step > 0) {
        $late_array_value = [$read_step, "late"];
        $late_text_value = "late " . $read_step;
    }
    echo $read_step, ": ", $late_text_value, " ", isset($late_array_value) ? count($late_array_value) : "none", " ", $kept_17_text, "\n";
    return $kept_0_text;
}
echo read_unset_frame(1), "\n";
echo read_unset_frame(0), "|\n";
echo read_unset_frame(2), "\n";
echo read_unset_frame(0), "|\n";
