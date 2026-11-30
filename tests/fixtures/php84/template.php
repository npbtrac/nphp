<!DOCTYPE html>
<html>
<head><title><?= htmlspecialchars('Posts & Pages') ?></title></head>
<body>
<?php $posts = ['First post', 'Second <post>']; ?>
<?php if ($posts): ?>
<ul>
<?php foreach ($posts as $i => $post): ?>
  <li data-index="<?= $i ?>"><?= htmlspecialchars($post) ?></li>
<?php endforeach; ?>
</ul>
<?php else: ?>
<p>No posts.</p>
<?php endif ?>
<p>The closing tag eats one newline: <?php echo 'A' ?>
B</p>
<?php
// A line comment ends at the closing tag ?>
<footer>Done</footer>
</body>
</html>
