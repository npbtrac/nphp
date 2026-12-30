<?php
// Everything epic 20 built so far, in a loop of 1,000,000 turns: the
// functions on types (story 1), that print or format (story 2), that look
// at a string (story 3), that change one (story 4) and on numbers (story 6). Every value comes from
// rand(), so no turn can use what another worked out. Totals that must be
// the same are counted in two ways and printed in pairs.
$seed_total = 0;
$seed_check = 0;
$division_total = 0;
$division_check = 0;
$round_total = 0;
$round_check = 0;
$extreme_total = 0;
$extreme_check = 0;
$float_total = 0;
$float_check = 0;
$base_total = 0;
$base_check = 0;
$type_total = 0;
$type_check = 0;
$format_total = 0;
$format_check = 0;
$text_total = 0;
$text_check = 0;
$change_total = 0;
$change_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    // Whole division and absolute numbers, worked out again with % and
    // a comparison.
    $division_number = rand(-1000000, 1000000);
    $division_part = rand(1, 999);
    $division_total += intdiv($division_number, $division_part) * $division_part + $division_number % $division_part;
    $division_check += $division_number;
    $division_total += abs($division_number);
    $division_check += $division_number < 0 ? -$division_number : $division_number;

    // What a value is, and a string made a number again.
    $typed_value = $division_part > 500 ? "$division_number" : $division_number;
    if (is_int($typed_value)) { $type_total++; }
    if (is_string($typed_value)) { $type_total += 2; }
    $type_check += $division_part > 500 ? 2 : 1;
    $type_total += intval($typed_value);
    $type_check += $division_number;

    // Rounding, of numbers with a fraction of eighths, and square roots.
    $eighth_count = rand(1, 800000);
    $eighth_number = $eighth_count / 8;
    $round_total += floor($eighth_number) * 8 + $eighth_count % 8;
    $round_check += $eighth_count;
    $round_total += ceil($eighth_number) - floor($eighth_number);
    $round_check += $eighth_count % 8 > 0;
    $round_total += round($eighth_number) - floor($eighth_number);
    $round_check += $eighth_count % 8 > 3;
    $cent_count = rand(1, 100000);
    if (round($cent_count / 100 + 0.001, 2) == $cent_count / 100) { $round_total++; }
    $round_check++;
    $root_number = rand(1, 30000);
    $round_total += sqrt($root_number * $root_number);
    $round_check += $root_number;

    // The least and the greatest of two and of three numbers.
    $first_number = rand(0, 1000);
    $second_number = rand(0, 1000);
    $extreme_total += max($first_number, $second_number) + min($first_number, $second_number);
    $extreme_check += $first_number + $second_number;
    $extreme_total += max($first_number, 500, $second_number);
    $extreme_check += $first_number > 500 || $second_number > 500 ? ($first_number > $second_number ? $first_number : $second_number) : 500;
    $extreme_total += min($first_number / 2, $second_number / 2) * 2;
    $extreme_check += $first_number < $second_number ? $first_number : $second_number;

    // Functions on floats, each undone by another.
    $power_number = rand(1, 100);
    $float_total += round(log(exp($power_number / 10)) * 10);
    $float_total += round(log10(pow(10, $power_number / 10)) * 10);
    $float_check += $power_number * 2;
    $float_total += fmod($power_number * 7.5, 7.5) + hypot($power_number * 3, $power_number * 4);
    $float_check += $power_number * 5;
    if (!is_nan(fdiv($power_number, 0)) && is_infinite(fdiv(-$power_number, 0))) { $float_total++; }
    $float_check++;

    // Numbers written in another base, and read again.
    $base_number = rand(0, 0xFFFFFF);
    $base_total += hexdec(dechex($base_number)) + bindec(decbin($base_number));
    $base_check += $base_number * 2;
    if (base_convert(dechex($base_number), 16, 8) === decoct($base_number)) { $base_total++; }
    $base_check++;

    // A number and a string formatted, and compared with the same string
    // with variables in it.
    $label_text = 'item' . $power_number;
    if (sprintf('%s: %d', $label_text, $base_number) === "$label_text: $base_number") { $format_total++; }
    $format_check++;

    // The same string measured, searched and cut.
    $label_length = strlen($label_text);
    $text_total += $label_length - 4;
    $text_check += $power_number > 99 ? 3 : ($power_number > 9 ? 2 : 1);
    $text_total += (int) substr($label_text, 4);
    $text_check += $power_number;
    $text_total += strpos($label_text, "$power_number") + strpos($label_text, 'm');
    $text_check += 7;
    if (str_contains($label_text, '9')) { $text_total++; }
    $text_check += $power_number % 10 === 9 || $power_number > 89 && $power_number < 100;

    // The same string changed, joined with others and taken apart again.
    if (strtoupper($label_text) === "ITEM$power_number") { $change_total++; }
    if (str_replace('item', 'no. ', $label_text) === "no. $power_number") { $change_total++; }
    if (trim(" $label_text\n") === $label_text) { $change_total++; }
    $change_total += (int) str_pad("$power_number", 5, '0', STR_PAD_LEFT);
    $change_check += 3 + $power_number;
    $part_list = explode(',', implode(',', [$label_text, $power_number]));
    $change_total += (int) $part_list[1];
    $change_check += $power_number;
}

// A row of numbers made twice from one seed, which rand() gives: the
// two totals agree.
$seed_number = rand(0, 1000000);
mt_srand($seed_number);
for ($row_index = 0; $row_index < 1000000; $row_index++) { $seed_total += mt_rand(1, 1000) + rand(1, 6); }
mt_srand($seed_number);
for ($row_index = 0; $row_index < 1000000; $row_index++) { $seed_check += mt_rand(1, 1000) + rand(1, 6); }
?>

totals
<?php
echo $type_total, ' ', $type_check, "\n";
echo $division_total, ' ', $division_check, "\n";
echo $round_total, ' ', $round_check, "\n";
echo $extreme_total, ' ', $extreme_check, "\n";
echo $float_total, ' ', $float_check, "\n";
echo $base_total, ' ', $base_check, "\n";
echo $seed_total, ' ', $seed_check, "\n";
echo number_format($format_total, 0, '', ''), ' ', number_format($format_check, 0, '', ''), "\n";
echo $text_total, ' ', $text_check, "\n";
echo $change_total, ' ', $change_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
