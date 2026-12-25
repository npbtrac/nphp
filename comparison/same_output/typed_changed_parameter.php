<?php
// A parameter the function changes, then gives back as a value its type
// refuses: the stack trace shows what it is changed to, of a call in a
// loop, whose body is copied.
declare(strict_types=1);
function change_value($given_value): string|bool|null {
    $given_value = 2.5;
    return $given_value;
}
function keep_value($given_value): int {
    return $given_value . '!';
}
$turn_count = rand(3, 3);
for ($turn_index = 0; $turn_index < $turn_count; $turn_index++) {
    if ($turn_index === 5) { echo keep_value(keep_value($turn_index)); }
    if ($turn_index === 1) { echo change_value(-2); }
}
