<?php
// One part of script-epic-17.php alone, in its loop of 1,000,000 turns:
// strings in every written form, and one character of a string. The
// numbers are in dev-docs/08-benchmarks.md; comparison/compare_parts.py
// measures them.
$number_total = 0;
$number_check = 0;
$given_total = 0;
$given_check = 0;
$choice_total = 0;
$choice_check = 0;
$text_count = 0;
$text_check = 0;
$cast_total = 0;
$cast_check = 0;
$branch_total = 0;
$branch_check = 0;
$loop_total = 0;
$loop_check = 0;
$colon_total = 0;
$colon_check = 0;
$print_total = 0;
$print_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    // Strings in every written form, and one character of a string.
    $loop_value = rand(10, 999);
    $label_text = "n{$loop_value}";
    if ($label_text[0] === 'n' && $label_text[1] > 0) { $text_count++; }
    if ($label_text === 'n' . $loop_value) { $text_count++; }
    $wide_text = "$label_text:\x41\t$loop_value";
    if ($wide_text === $label_text . ":A\t" . $loop_value) { $text_count++; }
    $long_text = <<<TEXT
        Label $label_text
        and {$loop_value}
        TEXT;
    if ($long_text !== $wide_text && $long_text[-1] == $loop_value % 10) { $text_count++; }
    $label_text[0] = 'm';
    if ($label_text === "m$loop_value") { $text_count++; }
    $text_check += 5;
}
?>

totals
<?php
echo $number_total, ' ', $number_check, "\n";
echo $given_total, ' ', $given_check, "\n";
echo $choice_total, ' ', $choice_check, "\n";
echo $text_count, ' ', $text_check, "\n";
echo $cast_total, ' ', $cast_check, "\n";
echo $branch_total, ' ', $branch_check, "\n";
echo $loop_total, ' ', $loop_check, "\n";
echo $colon_total, ' ', $colon_check, "\n";
echo $print_total, ' ', $print_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
exit;
