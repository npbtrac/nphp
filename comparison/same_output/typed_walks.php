<?php
// Types together with foreach and the array's own pointer: functions with
// types called in a walk, walks over parameters with types, values and
// keys of a walk that are converted, and next(), reset() and the others of
// a parameter with a type.
function show($value)
{
    if ($value === null) {
        return 'null';
    }
    if ($value === true || $value === false) {
        return $value ? 'true' : 'false';
    }
    if ($value === (array) $value) {
        $text = '[';
        foreach ($value as $key => $item) {
            $text .= show($key) . '=>' . show($item) . ',';
        }
        return $text . ']';
    }
    if ($value === (string) $value) {
        return "'" . $value . "'";
    }
    return ($value === (int) $value ? 'int ' : 'float ') . $value;
}

function to_int(int $number): int
{
    return $number;
}
function to_float(float $number): float
{
    return $number;
}
function to_text(string $text): string
{
    return $text;
}
function to_bool(bool $flag): bool
{
    return $flag;
}
function maybe_text(?string $text = null, int|float $size = 2): string|int
{
    return $text ?? $size;
}
function add_all(array $numbers): int
{
    $total = 0;
    foreach ($numbers as $number) {
        $total += $number;
    }
    return $total;
}
function add_floats(iterable $numbers, float $start = 1): float
{
    foreach ($numbers as $place => $number) {
        $start += $number * $place;
    }
    return $start;
}
function first_long(array $words, int $size): ?string
{
    foreach ($words as $word) {
        if ($size < 3) {
            return $word;
        }
        $size--;
    }
    return null;
}
function key_text(array $items): string
{
    foreach ($items as $key => $item) {
        if ($item === 'b') {
            return $key;
        }
    }
    return 'none';
}
function change_while_walked(array $items): array
{
    foreach ($items as $key => $item) {
        $items[$key] = $item * 2;
        $items[] = $item;
    }
    return $items;
}
function reuse_parameter(array $items, int $total = 0): int
{
    foreach ($items as $total) {
    }
    return $total;
}
function reuse_as_key(array $items, int $number, string $text = '9'): string
{
    foreach ($items as $number => $text) {
    }
    return $text . $number;
}
function look_around(array $items): string
{
    $text = show(current($items)) . show(next($items)) . show(key($items));
    $text .= show(end($items)) . show(prev($items)) . show(reset($items));
    return $text . show(next($items));
}
function look_at(iterable $items): mixed
{
    return current($items);
}
function look_at_key(array $items): int|string|null
{
    return key($items);
}
function next_int(array $items): int
{
    next($items);
    return current($items);
}
function last_float(array $items): float
{
    return end($items);
}
function walk_twice(array $rows): string
{
    $text = '';
    foreach ($rows as $row_key => $row) {
        foreach ($row as $key => $item) {
            $text .= to_text($row_key) . to_text($key) . to_float($item) . ' ';
            if ($item > 4) {
                continue 2;
            }
        }
    }
    return $text;
}

$mixed = [5, '6', 7.0, true, ' 8 ', '9.0'];
$whole = [1, 2, 3, 4];
$named = ['one' => 1, 2 => 'b', 'three' => 3.5];
for ($turn = 0; $turn < 3; $turn++) {
    $int_total = 0;
    $text_total = '';
    foreach ($mixed as $key => $item) {
        $int_total += to_int($item);
        $text_total .= to_text($item) . to_text($key) . show(to_float($item)) . show(to_bool($item));
        $int_total += to_int(number: $item) + to_int($key);
    }
    echo $int_total, ' ', $text_total, "\n";
    foreach ($whole as $item) {
        $item = to_float($item);
        echo show($item), ' ', show(maybe_text(size: $item)), ' ', show(maybe_text($item)), ' ';
    }
    echo show($item), "\n";
    foreach ($named as $key => $item) {
        echo show(to_text($key)), show(to_text($item)), show(maybe_text($key, 3)), ' ';
        echo show(call_user_func('to_text', $key)), show(call_user_func('to_bool', $item)), "\n";
    }
    echo show(add_all($whole)), show(add_all($mixed)), show(add_all([])), "\n";
    echo show(add_floats($whole)), show(add_floats($mixed, '2.5')), show(add_floats(numbers: [])), "\n";
    echo show(first_long(['a', 'bc', 7], '4')), show(first_long([8, 9], 1)), show(first_long([], 1)), "\n";
    echo show(key_text(['a', 'b'])), show(key_text(['x' => 'b'])), show(key_text([])), "\n";
    echo show(change_while_walked($whole)), show($whole), "\n";
    echo show(reuse_parameter($mixed, 3)), show(reuse_parameter([], '3')), "\n";
    echo show(reuse_as_key($named, 3)), show(reuse_as_key([], '3')), "\n";
    echo look_around($whole), look_around($named), look_around([]), show(current($whole)), "\n";
    next($whole);
    echo show(look_at($whole)), show(look_at_key($whole)), show(next_int($whole)), show(last_float($whole)), "\n";
    echo show(look_at([])), show(look_at_key([])), show(look_at_key($named)), show(next_int(['x', '12'])), "\n";
    reset($whole);
    echo walk_twice(['a' => [1, 2], 'b' => ['x' => 5, 'y' => 6], 3 => [], 4 => ['7', 8]]), "\n";
    foreach ([to_int('3'), to_float(3), to_text(3)] as $key => $value) {
        echo $key, show($value), ' ';
    }
    $moved = [1, 2, 3];
    while (to_int(key($moved) ?? 9) < 9) {
        echo show(to_text(current($moved))), ' ';
        next($moved);
    }
    echo "\n";
}
foreach ($mixed as $item) {
    echo show(to_int($item)), ' ';
}
foreach ([1, [2]] as $place => $item) {
    echo show(add_all($item === 1 ? [1] : $item)), ' ';
}
foreach ($named as $item) {
    echo show(add_all([to_int($item === 'b' ? 2 : 1)])), show(to_int($item)), "\n";
}
