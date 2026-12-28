<?php
// Closures and code from eval (epic 19, story 5).
$outside = 3;
$here = fn($number) => $number * $outside;
echo eval('return $here(4);'), eval('$copy = $here; return $copy(5);'), "\n";
eval('$there = function ($number) use ($outside) { return $number . $outside . __LINE__; };');
$outside = 9;
echo $there('n'), "\n";
eval('$arrow = fn($text) => $text . $outside;');
echo $arrow('a'), "\n";
for ($turn = 0; $turn < 3; $turn++) {
    $made = eval('return fn($a) => $a + $turn;');
    echo $made(10), ' ';
}
echo "\n";
eval('function make_there($n) { return function ($m) use ($n) { return $n . "-" . $m; }; }');
$first = make_there('one');
$second = make_there('two');
echo $first(1), $second(2), $first(3), "\n";
function run_code($given)
{
    return eval('return $given("in") . (function ($v) use ($given) { return $given($v); })("nested");');
}
echo run_code(fn($text) => "<$text>"), run_code($first), "\n";
eval('$as_value = make_there(...); $php_function = abs(...);');
echo $as_value('v')('w'), $php_function(-4), "\n";
echo eval('return 5 |> (fn($n) => $n + 1) |> abs(...);'), "\n";
echo $there === $there ? 'same' : 'other', $first == $second ? 'same' : 'other', is_callable($there) ? 'yes' : 'no', "\n";
unset($there, $made);
echo isset($there) ? 1 : 0, "\n";
