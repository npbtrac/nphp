<?php
// The types of returned values (epic 19, story 2) with no strict_types.
include 'typed_returns_1.inc';

function give_int($given_value): int { return $given_value; }
function give_float($given_value): float { return $given_value; }
function give_string($given_value): string { return $given_value; }
function give_bool($given_value): bool { return $given_value; }
function give_maybe_int($given_value): ?int { return $given_value; }
function give_int_or_string($given_value): int|string { return $given_value; }
function give_mixed($given_value): mixed { return $given_value; }
function give_array($given_value): array { return [$given_value, 'k' => $given_value]; }
function give_callable($given_value): callable { return $given_value; }
function give_nothing($given_value): void {
    echo '[', $given_value, ']';
    if ($given_value > 2) { return; }
    echo '[small]';
}
function give_early($given_value): int {
    if ($given_value === 1) { return '11'; }
    if ($given_value === 2) { return 2.0; }
    for ($turn_index = 0; $turn_index < 5; $turn_index++) {
        if ($turn_index === $given_value) { return $turn_index . '0'; }
    }
    return true;
}
function give_never(): never { echo "never returns\n"; exit(3); }

for ($turn_index = 0; $turn_index < 2; $turn_index++) {
    $some_number = rand(3, 3) + $turn_index;
    echo describe_value(give_int($some_number)), "\n";
    echo describe_value(give_int('' . $some_number)), "\n";
    echo describe_value(give_int($some_number + 0.0)), "\n";
    echo describe_value(give_int($some_number + 0.25)), "\n";
    echo describe_value(give_int($some_number > 1)), "\n";
    echo describe_value(give_float($some_number)), "\n";
    echo describe_value(give_float($some_number . '.5')), "\n";
    echo describe_value(give_string($some_number)), "\n";
    echo describe_value(give_string($some_number / 2)), "\n";
    echo describe_value(give_bool($some_number)), "\n";
    echo describe_value(give_bool('')), "\n";
    echo describe_value(give_maybe_int(null)), "\n";
    echo describe_value(give_maybe_int(" $some_number")), "\n";
    echo describe_value(give_int_or_string($some_number + 0.5)), "\n";
    echo describe_value(give_int_or_string(true)), "\n";
    echo describe_value(give_mixed($some_number)), "\n";
    echo describe_value(give_array($some_number)), "\n";
    echo describe_value(give_callable('give_int')), "\n";
    echo describe_value(give_nothing($some_number - 1)), "\n";
    echo describe_value(give_early($some_number)), "\n";
    echo describe_value(give_early($some_number - 2)), "\n";
    echo describe_value(give_early(9)), "\n";
    $function_name = $turn_index ? 'give_int' : 'give_string';
    echo describe_value($function_name('5')), "\n";
    echo describe_value(call_user_func($function_name, 6.0)), "\n";
}
register_shutdown_function('give_nothing', 1);
register_shutdown_function('give_int', '1.5');
give_never();
