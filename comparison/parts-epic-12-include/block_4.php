<?php
$block_count++;
$block_number = rand(1, 40);
?>
<div class="block-4">Block <?php echo $block_number ?>

<?php
$include_total = $include_total + require(__DIR__ . '/item_7.php');
$include_total = $include_total + include_once(__DIR__ . '/item_8.php');
?></div>
