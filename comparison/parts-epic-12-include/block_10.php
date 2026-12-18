<?php
$block_count++;
$block_number = rand(1, 100);
?>
<div class="block-10">Block <?php echo $block_number ?>

<?php
$include_total = $include_total + require(__DIR__ . '/item_19.php');
$include_total = $include_total + include_once(__DIR__ . '/item_20.php');
?></div>
