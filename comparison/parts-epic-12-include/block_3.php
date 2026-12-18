<?php
$block_count++;
$block_number = rand(1, 30);
?>
<div class="block-3">Block <?php echo $block_number ?>

<?php
$include_total = $include_total + require(__DIR__ . '/item_5.php');
$include_total = $include_total + include_once(__DIR__ . '/item_6.php');
?></div>
