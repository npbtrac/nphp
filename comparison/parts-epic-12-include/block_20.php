<?php
$block_count++;
$block_number = rand(1, 200);
?>
<div class="block-20">Block <?php echo $block_number ?>

<?php
$include_total = $include_total + require(__DIR__ . '/item_39.php');
$include_total = $include_total + include_once(__DIR__ . '/item_40.php');
?></div>
