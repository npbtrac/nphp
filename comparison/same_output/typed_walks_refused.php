<?php
// A value of a walk that a type refuses, in a function a walk calls: the
// stack trace shows the parameters as they are then.
function wants_list(array $items, int $depth = 1): int
{
    foreach ($items as $key => $depth) {
        $depth = wants_number($depth, $key);
    }
    return $depth;
}
function wants_number(int $number, string $name): int
{
    return $number + 1;
}

foreach ([[1, 2], ['a' => '3'], [], [4, 'x']] as $place => $items) {
    echo $place, ' ', wants_list($items), "\n";
}
