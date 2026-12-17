<?php
// Some of what each epic built, together in a loop of 1,000,000 turns.
// Each epic adds its lines. Every number comes from rand().
$number_total = 0;
$number_check = 0;
$include_total = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    // Epic 12: rand, +, ++, for, <, echo, text outside the tags, include.
    $first_number = rand(-1000000, -1) + rand(0, 1000000);
    $shown_number = rand(1, 100) + rand(1, 100);
    $number_total = $number_total + $first_number + $shown_number;
    $number_check = $shown_number + $first_number + $number_check;
    $end_number = rand(1, 5);
    for ($inner_index = 0; $inner_index < $end_number; $inner_index++) {
        $number_total = $number_total + $inner_index;
        $number_check = $inner_index + $number_check;
        $first_number++;
    }
    echo $first_number;
    ?> first
<?php
    $include_total = $include_total + include('parts-epic-12/view.php');
}
?>

totals
<?php
echo $number_total;
?> <?php
echo $number_check;
?>

<?php
echo $include_total;
