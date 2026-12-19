<?php
// One part of script-epic-13.php alone, in its loop of 1,000,000 turns:
// strings in both quotes with escapes, and . with every type. The
// numbers are in dev-docs/08-benchmarks.md; comparison/compare_parts.py
// measures them.
$whole_total = 0;
$whole_check = 0;
$float_total = 0.5;
$float_check = 0.5;
$text_same = 0;
$text_check = 0;
$numeric_total = 0.5;
$numeric_check = 0.5;
$compare_count = 0;
$compare_check = 0;
$branch_count = 0;
$branch_check = 0;
$while_total = 0;
$while_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    // Values the other parts give it in the whole script.
    $left_number = rand(-1000000, 1000000);
    $eighths = rand(-8000, 8000) / 8;
    $too_large = 9223372036854775807 + rand(1, 9);
    $large_float = 1e18 * rand(1, 9);
    $turn_count++;
    // Strings: single and double quotes, escapes, . with every type.
    $number_text = 'n' . rand(0, 999);
    $float_text = $eighths . "\t";
    $mixed_text = $number_text . '-' . $left_number . ':' . true . false . null . "\n";
    $quoted_text = 'it\'s \\ ' . "say \"$\" now";
    $joined_text = $mixed_text . $quoted_text . $too_large . ' ' . $large_float;
    if ($mixed_text === $number_text . '-' . $left_number . ":1\n") { $text_same++; }
    if ($quoted_text == "it's \\ say \"\$\" now") { $text_same++; }
    if ($joined_text != $mixed_text . $quoted_text) { $text_same++; }
    $text_check = $text_check + 3;
}
?>

totals
<?php
echo $whole_total, ' ', $whole_check, "\n";
echo $float_total, ' ', $float_check, "\n";
echo $text_same, ' ', $text_check, "\n";
echo $numeric_total, ' ', $numeric_check, "\n";
echo $compare_count, ' ', $compare_check, "\n";
echo $branch_count, ' ', $branch_check, "\n";
echo $while_total, ' ', $while_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
