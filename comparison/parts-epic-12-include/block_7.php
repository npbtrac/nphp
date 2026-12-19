<?php
$block_count++;
$block_number = rand(1, 70);
?>
<div class="block-7">Block <?php echo $block_number ?>

<?php
$include_total = $include_total + require(__DIR__ . '/item_13.php');
$include_total = $include_total + include_once(__DIR__ . '/item_14.php');
?></div>
