<?php
// Strings and arrays taken and given back many times under a memory
// limit: what the script holds goes up and down with them, and the most
// it held never goes below it. The numbers are nphp's own, so only what
// compares them is printed.
ini_set('memory_limit', '8M');
$long_text = 'x';
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $long_text = $long_text . $long_text;
}
$kept_items = [];
$text_total = 0;
$usage_marks = '';
for ($turn_index = 0; $turn_index < 3000; $turn_index++) {
    // Given back in the same turn.
    $short_text = 'turn ' . $turn_index;
    $small_list = [$turn_index, $short_text, [$long_text . $turn_index % 7]];
    $text_total += count($small_list) + count($small_list[2]) + ($small_list[1] === 'turn ' . $turn_index);
    unset($small_list);
    // Held, then given back all at once.
    $kept_items[$turn_index % 50] = $long_text . $long_text . $turn_index;
    if ($turn_index % 500 == 499) {
        $held_usage = memory_get_usage();
        $kept_items = [];
        $usage_marks .= $held_usage > memory_get_usage() + 200000 ? 'd' : 's';
        $usage_marks .= memory_get_peak_usage() >= $held_usage ? '.' : '!';
    }
}
echo $text_total, ' ', count($kept_items), ' ', $usage_marks, "\n";
// Much held at once: counted, then given back.
$small_usage = memory_get_usage();
$wide_text = $long_text;
for ($turn_index = 0; $turn_index < 9; $turn_index++) {
    $wide_text = $wide_text . $wide_text;
}
echo memory_get_usage() > $small_usage + 2000000 ? 'held' : 'small', ' ';
echo memory_get_usage(true) > 2097152 ? 'pieces' : 'one', ' ';
echo ini_set('memory_limit', '8M'), ' ';
$wide_text = '';
echo memory_get_usage() < $small_usage + 200000 ? 'back' : 'held', ' ';
echo memory_get_peak_usage() > $small_usage + 2000000 ? 'peak' : 'lost', "\n";
// The same turns again, with keys.
for ($turn_index = 0; $turn_index < 300; $turn_index++) {
    $small_list = ['k' . $turn_index => [$long_text . $turn_index], $turn_index => $turn_index];
    $text_total += count($small_list) + count($small_list['k' . $turn_index]) + $small_list[$turn_index];
}
echo $text_total, ' ', memory_get_usage() < $small_usage + 200000 ? 'back' : 'held', "\n";
