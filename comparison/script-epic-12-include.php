<?php
// include, on 100 files that include each other: each of the 10 pages
// includes 3 blocks, and each block includes 2 items. Every file is
// included once, so nothing kept from an earlier include can serve.
// Totals that must be the same are counted in two ways and printed in
// pairs.
$include_total = 0;
$page_count = 0;
$block_count = 0;
$item_count = 0;
$number_total = 0;
$number_check = 0;
// Written names: 50 files.
$include_total = $include_total + include('parts-epic-12-include/page_1.php');
$include_total = $include_total + include('parts-epic-12-include/page_2.php');
$include_total = $include_total + include('parts-epic-12-include/page_3.php');
$include_total = $include_total + include('parts-epic-12-include/page_4.php');
$include_total = $include_total + include('parts-epic-12-include/page_5.php');
// Names worked out while it runs: the other 50.
for ($page_number = 6; $page_number < 11; $page_number++) {
    $page_path = __DIR__ . '/parts-epic-12-include/page_' . $page_number . '.php';
    $include_total = $include_total + include($page_path);
}
?>

totals
<?php
echo $number_total;
?> <?php
echo $number_check;
?>

<?php
echo $page_count + $block_count + $item_count;
?> <?php
echo $include_total;
