<?php
// A row whose value can't be a key: the rows after it are read too, and
// give their warnings before the error.
$rows = [['id' => 1.5, 'w' => 1], ['id' => [7], 'w' => 2], ['id' => 1e30, 'w' => 3], ['id' => 2.5, 'w' => 4]];
echo count(array_column($rows, 'w')), "\n";
$column = array_column($rows, 'w', 'id');
echo count($column), "\n";
