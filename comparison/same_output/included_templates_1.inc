<!doctype html>
<p>Before <?= $name ?></p>
<?php $total = 0; ?>

<?php for ($turn = 0; $turn < $items; $turn++) { ?>
  <li><?= $turn, "." ?></li>
<?php } ?>
<?php if ($turn > 2): ?>
many
<?php else: ?>
few
<?php endif ?>
last line