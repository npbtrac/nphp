<?php
$block_count++;
$block_number = rand(1, 160);
?>
<div class="block-16">Block <?php echo $block_number ?>

<?php
$include_total = $include_total + require(__DIR__ . '/item_31.php');
$include_total = $include_total + include_once(__DIR__ . '/item_32.php');
?></div>
