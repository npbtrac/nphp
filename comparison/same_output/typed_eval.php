<?php
// Code given to eval that uses what few scripts do: types and their
// conversions, walks, the array's pointer, warnings, deprecations and a
// value a type refuses. A compiled program maps the code for these apart
// from the rest of its piece for eval.
function on_error($level, $message, $file, $line)
{
    echo '[', $level, ' ', $message, ' ', $line, ']';
    return true;
}
eval('function eval_float(float $number, ?string $text = null): string { return $text . $number; }
function eval_total(iterable $items): int { $total = 0; foreach ($items as $key => $item) { $total += $item * 2; } return $total; }
function eval_next(array $items): int|string|null { next($items); return key($items); }');
for ($turn = 0; $turn < 3; $turn++) {
    echo eval('return eval_float(3, 7) . eval_float("2.5");'), ' ';
    echo eval('return eval_total([1, 2.5, "3"]);'), ' ', eval('return eval_next([1, 2]) . eval_next(["a" => 1, "b" => 2]);'), "\n";
}
set_error_handler('on_error');
echo eval('return eval_total([$missing_name, 1]);'), "\n";
echo eval('$list = [1]; return $list[5] ?? "none";'), eval('return $list[6];'), "\n";
echo eval('return 7 % 2.5;'), eval('return "5 apples" + 1;'), "\n";
echo eval('return 2 ** 70;'), ' ', eval('return 1e100 . "";'), ' ', eval('return 0.1 + 0.2;'), ' ', eval('return PHP_INT_MAX + 1;'), "\n";
restore_error_handler();
echo eval('return $other_name;'), eval('return [1][3];'), "\n";
eval('echo eval_total(5);');
