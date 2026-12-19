<?php
$block_count++;
$block_number = rand(1, 90);
?>
<div class="block-9">Block <?php echo $block_number ?>

<?php
$include_total = $include_total + require(__DIR__ . '/item_17.php');
$include_total = $include_total + include_once(__DIR__ . '/item_18.php');
?></div>
