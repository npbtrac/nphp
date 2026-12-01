<?php
// Built-in functions declared by an extension's stub: PHP's argument
// rules for internal functions, named arguments, and messages that point
// at the calling line.
function show_error(callable $callback): void
{
    try {
        $callback();
    } catch (Throwable $caught_error) {
        echo get_class($caught_error), ': ', $caught_error->getMessage(),
            ' @', $caught_error->getLine(), "\n", $caught_error->getTraceAsString(), "\n";
    }
}

echo strtoupper('abc'), ' ', str_repeat('ab', 3), "\n";
var_dump(str_contains('hello', 'll'), str_starts_with(needle: 'he', haystack: 'hello'));
var_dump(function_exists('str_repeat'), function_exists('STR_REPEAT'), is_callable('str_ends_with'));
var_dump(PHP_ROUND_HALF_UP, M_PI, INF, NAN !== NAN);
show_error(fn () => str_repeat());
show_error(fn () => str_repeat('a', 1, 2));
show_error(fn () => str_repeat('a', 'x'));
show_error(fn () => str_repeat('a', -1));
show_error(fn () => str_repeat(string: 'a', other: 2));
echo str_repeat(null, 2), "|\n";
echo str_repeat('ab', 1.5), "\n";
$repeat_name = 'str_repeat';
echo $repeat_name('-', 3), "\n";
echo implode_strings(), "\n";

function implode_strings(): string
{
    return strtolower('X') . str_repeat('y', 2);
}
