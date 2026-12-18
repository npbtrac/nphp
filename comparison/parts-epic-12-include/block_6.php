<?php
$block_count++;
$block_number = rand(1, 60);
?>
<div class="block-6">Block <?php echo $block_number ?>

<?php
$include_total = $include_total + require(__DIR__ . '/item_11.php');
$include_total = $include_total + include_once(__DIR__ . '/item_12.php');
?></div>
