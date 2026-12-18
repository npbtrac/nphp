<?php
$block_count++;
$block_number = rand(1, 120);
?>
<div class="block-12">Block <?php echo $block_number ?>

<?php
$include_total = $include_total + require(__DIR__ . '/item_23.php');
$include_total = $include_total + include_once(__DIR__ . '/item_24.php');
?></div>
