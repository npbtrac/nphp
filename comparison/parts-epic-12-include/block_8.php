<?php
$block_count++;
$block_number = rand(1, 80);
?>
<div class="block-8">Block <?php echo $block_number ?>

<?php
$include_total = $include_total + require(__DIR__ . '/item_15.php');
$include_total = $include_total + include_once(__DIR__ . '/item_16.php');
?></div>
