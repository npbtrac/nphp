<?php
declare(strict_types=1);

try {
    echo str_repeat('a', '2');
} catch (TypeError $type_error) {
    echo $type_error->getMessage(), ' @', $type_error->getLine(), "\n";
}
try {
    echo str_repeat(null, 2);
} catch (TypeError $type_error) {
    echo $type_error->getMessage(), "\n";
}
echo str_repeat('a', 2), "\n";
