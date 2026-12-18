<?php
$block_count++;
$block_number = rand(1, 110);
?>
<div class="block-11">Block <?php echo $block_number ?>

<?php
$include_total = $include_total + require(__DIR__ . '/item_21.php');
$include_total = $include_total + include_once(__DIR__ . '/item_22.php');
?></div>
