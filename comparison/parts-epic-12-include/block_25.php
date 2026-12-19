<?php
$block_count++;
$block_number = rand(1, 250);
?>
<div class="block-25">Block <?php echo $block_number ?>

<?php
$include_total = $include_total + require(__DIR__ . '/item_49.php');
$include_total = $include_total + include_once(__DIR__ . '/item_50.php');
?></div>
