<?php
// Arrow functions, functions as values and the pipe (epic 19, story 5).
$factor = 3;
$times = fn($number) => $number * $factor;
$factor = 100;
echo $times(5), "\n";
$nested = fn($a) => fn($b) => $a . $b . $factor;
echo $nested(1)(2), "\n";
$write = fn() => $factor = 'inside';
echo $write(), $factor, "\n";
$add_text = fn() => $factor .= 'x';
echo $add_text(), $add_text(), $factor, "\n";
$sign = fn($n) => $n > 0 ? 'above' : ($n < 0 ? 'below' : 'zero');
echo $sign(5), $sign(-5), $sign(0), "\n";
$choose = fn($n) => match (true) { $n > 5 => 'big', default => 'small' };
echo $choose(9), $choose(1), "\n";
$typed = fn(int|string $n = 7, ...$rest): string => $n . count($rest);
echo $typed(), $typed('a', 1, 2), $typed(n: 4), "\n";
$held = [1, 2, 3];
$count_held = fn() => count($held);
$held[] = 4;
echo $count_held(), count($held), "\n";
$quiet = fn() => $never_set ?? 'not set';
echo $quiet(), "\n";
$warned = fn() => $never_set;
echo $warned(), "|\n";

function call_with_local($given)
{
    $local = 'local';
    $inner = fn($x) => $x . $given . $local;
    $local = 'changed';
    return $inner('i-');
}
echo call_with_local('g-'), "\n";

// Functions as values.
function join_two($first, $second = 'none')
{
    return $first . '-' . $second;
}
$join = join_two(...);
echo $join(1, 2), ' ', $join('a'), ' ', $join(second: 's', first: 'f'), "\n";
echo $join === $join ? 'same' : 'other', join_two(...) == join_two(...) ? ' equal' : ' other', "\n";
$again = $join(...);
echo $again('again'), "\n";
$name = 'join_two';
$from_name = $name(...);
echo $from_name(3, 4), "\n";
$absolute = abs(...);
echo $absolute(-6), ' ', call_user_func($absolute, -7), "\n";
echo is_callable(abs(...)) ? 'callable' : 'not', "\n";
$typed_function = fn(callable $given, $value) => $given($value);
echo $typed_function(abs(...), -8), $typed_function('abs', -9), $typed_function($times, 2), "\n";

// The pipe.
function add_one($number)
{
    return $number + 1;
}
echo 1 |> add_one(...) |> add_one(...) |> 'add_one', "\n";
echo 'a' . 'b' |> (fn($text) => "[$text]"), "\n";
echo 5 |> $times |> (fn($number) => $number . '!'), "\n";
$steps = [fn($number) => $number * 5, add_one(...)];
echo 2 |> $steps[0] |> $steps[1], "\n";
$result = 1 + 2 |> add_one(...);
echo $result, "\n";

// The same in a loop, many times.
$sum = 0;
for ($turn = 0; $turn < 2000; $turn++) {
    $sum += $times($turn) + add_one(...)($turn) + ($turn |> add_one(...));
}
echo $sum, "\n";
