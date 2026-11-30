<?php

declare(strict_types=1);

namespace App;

/** Adds two integers. */
function add(int $a, int $b): int
{
    return $a + $b;
}

$name = 'world';
echo "Hello, {$name}! 2 + 3 = " . add(2, 3) . "\n";
