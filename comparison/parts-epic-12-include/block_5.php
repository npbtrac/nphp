<?php
$block_count++;
$block_number = rand(1, 50);
?>
<div class="block-5">Block <?php echo $block_number ?>

<?php
$include_total = $include_total + require(__DIR__ . '/item_9.php');
$include_total = $include_total + include_once(__DIR__ . '/item_10.php');
?></div>
