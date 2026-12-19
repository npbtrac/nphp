<section class="page-1">
<?php
$page_count++;
$include_total = $include_total + require_once(__DIR__ . '/block_1.php');
$include_total = $include_total + include(__DIR__ . '/block_2.php');
$include_total = $include_total + include(__DIR__ . '/block_3.php');
?></section>
