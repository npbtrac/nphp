<?php
$block_count++;
$block_number = rand(1, 210);
?>
<div class="block-21">Block <?php echo $block_number ?>

<?php
$include_total = $include_total + require(__DIR__ . '/item_41.php');
$include_total = $include_total + include_once(__DIR__ . '/item_42.php');
?></div>
