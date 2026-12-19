<?php
// One part of script-epic-13.php alone, in its loop of 1,000,000 turns:
// floats written and from /, mixed with whole numbers, ++ and --, and a
// whole number too large for 64 bits. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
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
    $turn_count++;
    /* Floats: written, from /, mixed with whole numbers, -- and ++,
       and a whole number too large for 64 bits. */
    $eighths = rand(-8000, 8000) / 8;
    $float_sum = $eighths + 0.25 + rand(0, 100);
    $float_product = $eighths * 2.0;
    $float_difference = 1.5 - $eighths;
    $stepped_float = $eighths;
    $stepped_float++;
    $stepped_float--;
    $stepped_float--;
    $float_total = $float_total + $float_sum + $float_product + $float_difference + $stepped_float;
    $float_check = $float_check + $eighths * 3 + 0.25 + ($float_sum - $eighths - 0.25) + 1.5 - 1;
    $too_large = 9223372036854775807 + rand(1, 9);
    $large_float = 1e18 * rand(1, 9);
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
