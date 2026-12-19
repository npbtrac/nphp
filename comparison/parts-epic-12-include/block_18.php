<?php
$block_count++;
$block_number = rand(1, 180);
?>
<div class="block-18">Block <?php echo $block_number ?>

<?php
$include_total = $include_total + require(__DIR__ . '/item_35.php');
$include_total = $include_total + include_once(__DIR__ . '/item_36.php');
?></div>
