<?php
$block_count++;
$block_number = rand(1, 140);
?>
<div class="block-14">Block <?php echo $block_number ?>

<?php
$include_total = $include_total + require(__DIR__ . '/item_27.php');
$include_total = $include_total + include_once(__DIR__ . '/item_28.php');
?></div>
