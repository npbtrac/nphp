<?php
$block_count++;
$block_number = rand(1, 150);
?>
<div class="block-15">Block <?php echo $block_number ?>

<?php
$include_total = $include_total + require(__DIR__ . '/item_29.php');
$include_total = $include_total + include_once(__DIR__ . '/item_30.php');
?></div>
