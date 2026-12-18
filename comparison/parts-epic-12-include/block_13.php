<?php
$block_count++;
$block_number = rand(1, 130);
?>
<div class="block-13">Block <?php echo $block_number ?>

<?php
$include_total = $include_total + require(__DIR__ . '/item_25.php');
$include_total = $include_total + include_once(__DIR__ . '/item_26.php');
?></div>
