<?php
// Loops whose whole turn is one element of a list added to a total, or
// one sum put at a list's end: every turn gives what it gives alone, for
// lists with places taken out, values that are no whole numbers, totals
// that leave the whole numbers, limits past the list's end and lists that
// something else holds too.
$number_list = [];
for ($item_index = 0; $item_index < 40; $item_index++) {
    $number_list[] = 3 + $item_index;
}
$list_total = 0;
for ($item_index = 0; $item_index < 40; $item_index++) {
    $list_total += $number_list[$item_index];
}
echo $list_total, ' ', count($number_list), ' ', $item_index, "\n";
// The limit in a variable, a start past 0, a limit of one turn.
$item_limit = count($number_list);
$list_total = 0;
for ($item_index = 7; $item_index < $item_limit; $item_index++) {
    $list_total += $number_list[$item_index];
}
echo $list_total, ' ', $item_index, "\n";
for ($item_index = 39; $item_index < 40; $item_index++) {
    $list_total += $number_list[$item_index];
}
echo $list_total, ' ', $item_index, "\n";
// Values that are no whole numbers among them, and a place taken out.
$mixed_list = [1, 2, '3', 4.5, true, null, 7, '8 apples', 9, 10];
unset($mixed_list[8]);
$mixed_list[8] = 90;
$mixed_total = 0;
for ($item_index = 0; $item_index < 10; $item_index++) {
    $mixed_total += (int) $mixed_list[$item_index];
}
echo $mixed_total, "\n";
$mixed_total = 0;
for ($item_index = 0; $item_index < 7; $item_index++) {
    $mixed_total += $mixed_list[$item_index];
}
echo $mixed_total, ' ', $item_index, "\n";
$holed_list = [5, 6, 7, 8, 9, 10];
unset($holed_list[2]);
$holed_total = 0;
for ($item_index = 0; $item_index < 6; $item_index++) {
    $holed_total += $holed_list[$item_index] ?? 100;
}
echo $holed_total, "\n";
// A total that leaves the whole numbers on the way, and one that starts
// as another type.
$large_list = [1, 2, PHP_INT_MAX - 4, 5, 6, 7];
$large_total = 0;
for ($item_index = 0; $item_index < 6; $item_index++) {
    $large_total += $large_list[$item_index];
}
echo $large_total, ' ', $item_index, "\n";
$float_total = 0.5;
$text_total = '10';
$null_total = null;
for ($item_index = 0; $item_index < 6; $item_index++) {
    $float_total += $number_list[$item_index];
}
for ($item_index = 0; $item_index < 6; $item_index++) {
    $text_total += $number_list[$item_index];
}
for ($item_index = 0; $item_index < 6; $item_index++) {
    $null_total += $number_list[$item_index];
}
echo $float_total, ' ', $text_total, ' ', $null_total, "\n";
// A table read by whole-number keys, and a string read by its offsets.
$keyed_table = [0 => 4, 1 => 5, 'name' => 6, 2 => 7, 3 => 8];
$keyed_total = 0;
for ($item_index = 0; $item_index < 4; $item_index++) {
    $keyed_total += $keyed_table[$item_index];
}
echo $keyed_total, "\n";
$digit_text = '48151623';
$digit_total = 0;
for ($item_index = 0; $item_index < 8; $item_index++) {
    $digit_total += $digit_text[$item_index];
}
echo $digit_total, "\n";
// Many loops in a loop: lists of every length up to 70, filled and read.
$grand_total = 0;
$grand_count = 0;
for ($list_length = 1; $list_length <= 70; $list_length++) {
    $grown_list = [];
    $first_number = $list_length * 3;
    for ($item_index = 0; $item_index < $list_length; $item_index++) {
        $grown_list[] = $first_number + $item_index;
    }
    for ($item_index = 0; $item_index < $list_length; $item_index++) {
        $grand_total += $grown_list[$item_index];
    }
    $grand_count += count($grown_list);
    // The other way round: the key first, then the other number.
    $turned_list = [100];
    for ($item_index = 0; $item_index < $list_length; $item_index++) {
        $turned_list[] = $item_index + $first_number;
    }
    $grand_total += $turned_list[$list_length] - $turned_list[0] + count($turned_list);
}
echo $grand_total, ' ', $grand_count, "\n";
// A list something else holds is copied by its first new element.
$shared_list = [1, 2, 3];
$kept_list = $shared_list;
for ($item_index = 0; $item_index < 9; $item_index++) {
    $shared_list[] = 10 + $item_index;
}
echo count($shared_list), ' ', count($kept_list), ' ', $shared_list[11], ' ', $kept_list[2], "\n";
// Sums that leave the whole numbers, a list after its last place was
// taken out, a table, and a variable with no array yet.
$wide_list = [];
$wide_start = PHP_INT_MAX - 3;
for ($item_index = 0; $item_index < 6; $item_index++) {
    $wide_list[] = $wide_start + $item_index;
}
echo count($wide_list), ' ', $wide_list[3] === PHP_INT_MAX ? 'whole' : 'other', ' ';
echo $wide_list[4] === (float) PHP_INT_MAX + 1 ? 'float' : 'other', "\n";
$cut_list = [1, 2, 3, 4];
unset($cut_list[3]);
for ($item_index = 0; $item_index < 5; $item_index++) {
    $cut_list[] = 20 + $item_index;
}
echo count($cut_list), ' ', $cut_list[4], ' ', $cut_list[8], ' ', isset($cut_list[3]) ? 'set' : 'none', "\n";
$named_table = ['name' => 1, 5 => 2];
for ($item_index = 0; $item_index < 5; $item_index++) {
    $named_table[] = 30 + $item_index;
}
echo count($named_table), ' ', $named_table[6], ' ', $named_table[10], "\n";
for ($item_index = 0; $item_index < 5; $item_index++) {
    $fresh_list[] = 40 + $item_index;
}
echo count($fresh_list), ' ', $fresh_list[0], ' ', $fresh_list[4], "\n";
// The other number is a float, then a string: no whole numbers.
$half_number = 0.5;
$half_list = [];
for ($item_index = 0; $item_index < 4; $item_index++) {
    $half_list[] = $half_number + $item_index;
}
$text_number = '7';
for ($item_index = 0; $item_index < 4; $item_index++) {
    $half_list[] = $text_number + $item_index;
}
echo $half_list[3], ' ', $half_list[7], ' ', count($half_list), "\n";
// A limit past the list's end: PHP's warning for each key that is not
// there, and the total goes on.
$short_list = [1, 2, 3];
$short_total = 0;
for ($item_index = 0; $item_index < 5; $item_index++) {
    $short_total += $short_list[$item_index];
}
echo $short_total, ' ', $item_index, "\n";
