<?php
// include, on 100 files that include each other: each of the 10 pages
// includes 3 blocks, and each block includes 2 items. A turn includes 200
// files, so 5,000 turns include 1,000,000. Totals that must be the same
// are counted in two ways and printed in pairs.
$include_total = 0;
$page_count = 0;
$block_count = 0;
$item_count = 0;
$number_total = 0;
$number_check = 0;
for ($turn_index = 0; $turn_index < 5000; $turn_index++) {
    // Fixed names: the 100 files, once each.
    $include_total = $include_total + include('parts-epic-12-include/page_1.php');
    $include_total = $include_total + include('parts-epic-12-include/page_2.php');
    $include_total = $include_total + include('parts-epic-12-include/page_3.php');
    $include_total = $include_total + include('parts-epic-12-include/page_4.php');
    $include_total = $include_total + include('parts-epic-12-include/page_5.php');
    $include_total = $include_total + include('parts-epic-12-include/page_6.php');
    $include_total = $include_total + include('parts-epic-12-include/page_7.php');
    $include_total = $include_total + include('parts-epic-12-include/page_8.php');
    $include_total = $include_total + include('parts-epic-12-include/page_9.php');
    $include_total = $include_total + include('parts-epic-12-include/page_10.php');
    // Names worked out while it runs: 10 pages that rand() picks.
    for ($page_index = 0; $page_index < 10; $page_index++) {
        $page_path = __DIR__ . '/parts-epic-12-include/page_' . rand(1, 10) . '.php';
        $include_total = $include_total + include($page_path);
    }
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
