<?php
$block_count++;
$block_number = rand(1, 20);
?>
<div class="block-2">Block <?php echo $block_number ?>

<?php
$include_total = $include_total + require(__DIR__ . '/item_3.php');
$include_total = $include_total + include_once(__DIR__ . '/item_4.php');
?></div>
