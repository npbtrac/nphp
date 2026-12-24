<?php
// `$list = []` for a variable that holds a list: what comes after must be
// what a new array gives, whatever the old one held and whoever else
// used it.
$kept_lists = [];
$text_total = '';
$number_total = 0;
for ($turn_index = 0; $turn_index < 40; $turn_index++) {
    $number_list = [];
    $text_list = [];
    $mixed_list = [];
    for ($item_index = 0; $item_index < $turn_index % 7; $item_index++) {
        $number_list[] = $turn_index + $item_index;
        $text_list[] = 't' . $item_index;
        $mixed_list[] = [$item_index, 'x' . $turn_index];
    }
    $number_total += count($number_list) + count($text_list) + count($mixed_list);
    if ($turn_index % 7 > 2) {
        $number_total += $number_list[2] + $mixed_list[1][0];
        $text_total .= $text_list[0] . $mixed_list[2][1];
    }
    // The old list used by another variable, changed to a table, with a
    // place taken out, with a key past its end.
    if ($turn_index % 5 == 0) {
        $kept_lists[] = $number_list;
    }
    if ($turn_index % 5 == 1) {
        $number_list['key'] = 1;
        $text_list[10] = 'far';
    }
    if ($turn_index % 5 == 2 && count($number_list) > 1) {
        unset($number_list[0]);
        unset($text_list[count($text_list) - 1]);
    }
    if ($turn_index % 5 == 3) {
        $number_list = [];
        $number_list[] = 'again';
        $number_list[5] = 'five';
        $number_list[] = 'six';
        $text_total .= count($number_list) . $number_list[6];
    }
}
echo $number_total, ' ', $text_total, "\n";
echo count($kept_lists), " ", count($kept_lists[6]), " ", $kept_lists[6][1], " ", count($kept_lists[0]), "\n";
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $shown_list = [];
    $shown_list[] = $turn_index;
    $shown_list[] = 'v' . $turn_index;
    echo count($shown_list), $shown_list[0], $shown_list[1], isset($shown_list[2]) ? 'set' : 'none', "\n";
    $shown_list[3] = 1;
    $shown_list = [];
    echo count($shown_list), isset($shown_list[0]) ? 'set' : 'none', $shown_list == [] ? 'empty' : 'full', "\n";
    $shown_list[] = 'first';
    echo $shown_list[0], count($shown_list), "\n";
}
