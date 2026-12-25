<?php
// `extract` in a file with `strict_types`: a prefix that is a whole number
// stops the script.
declare(strict_types=1);
$item_list = ['a' => rand(1, 1)];
echo extract($item_list, EXTR_PREFIX_ALL, 'p'), $p_a, "\n";
echo extract($item_list, EXTR_PREFIX_ALL, rand(5, 5)), "\n";
