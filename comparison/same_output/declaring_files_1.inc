<b>first <?php echo $i; ?></b>
<?php
$shown_names = $shown_names . 'first ';
for ($step = 0; $step < 3; $step++) {
    echo count_first_part($step), ' ';
}
function count_first_part($number)
{
    if ($number < 1) {
        return 0;
    }
    return $number + count_first_part($number - 1);
}
function show_first_part($number)
{
    $text = 'first';
    echo $missing_value;
    include 'declaring_files_3.inc';
    return $text . ' ' . $number * 2.5 . ' ' . count_first_part($number) . ' ' . __LINE__;
}
return 'end of the first';
