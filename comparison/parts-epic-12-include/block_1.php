<?php
$block_count++;
$block_number = rand(1, 10);
?>
<div class="block-1">Block <?php echo $block_number ?>

<?php
$include_total = $include_total + require(__DIR__ . '/item_1.php');
$include_total = $include_total + include_once(__DIR__ . '/item_2.php');
?></div>
