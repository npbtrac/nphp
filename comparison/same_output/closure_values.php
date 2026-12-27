<?php
// Closures: what they take along, by value and by reference, what they
// keep between calls, and where they can be held (epic 19, story 5).
$outside = 5;
$counter = 0;
$add = function ($number) use ($outside, &$counter) {
    $counter++;
    $outside += $number;
    return $outside;
};
$outside = 100;
echo $add(1), ' ', $add(2), ' ', $counter, ' ', $outside, "\n";

$counter = 'text';
$read = function () use (&$counter) {
    return $counter;
};
$counter .= ' more';
echo $read(), "\n";

// One made in a function keeps what it took after the call ended.
function make_adder($first)
{
    static $made = 0;
    $made++;
    return function ($second) use ($first, $made) {
        static $calls = 10;
        return $made . ':' . ($first + $second) . ':' . ++$calls;
    };
}
$one = make_adder(1);
$two = make_adder(20);
echo $one(1), ' ', $one(2), ' ', $two(3), ' ', $one(4), ' ', $two(5), "\n";
$copy = $one;
echo $copy(6), ' ', $one(7), "\n";

// Closures in closures.
$outer = function ($a) {
    return function ($b) use ($a) {
        return function ($c) use ($a, $b) {
            return "$a$b$c";
        };
    };
};
echo $outer(1)(2)(3), $outer('a')('b')('c'), "\n";

// One that calls itself.
$sum_to = function ($number) use (&$sum_to) {
    return $number ? $number + $sum_to($number - 1) : 0;
};
echo $sum_to(50), "\n";

// Held in arrays, given to functions, called where they are made.
$list = ['first' => function () { return 'in an array'; }, [fn() => 'deep']];
echo $list['first'](), ', ', $list[0][0](), ", {$list['first']()}\n";
function apply_each($items, callable $given)
{
    $result = '';
    foreach ($items as $key => $item) {
        $result .= $given($item, $key) . ';';
    }
    return $result;
}
echo apply_each(['x' => 1, 'y' => 2], function ($item, $key) { return $key . $item * 3; }), "\n";
$total = 0;
apply_each([1, 2, 3], function ($item) use (&$total) { $total += $item; });
echo $total, ' ', (function () { return 'at once'; })(), "\n";

// A closure as a default value is a new one for each call that needs it.
function count_with($given = static function () { static $calls = 0; return ++$calls; })
{
    return $given() . $given();
}
echo count_with(), count_with(), count_with(fn() => 'z'), "\n";
$inner_default = function ($given = static function ($text) { return $text . '!'; }) {
    return $given('default');
};
echo $inner_default(), $inner_default(), "\n";

// Types, values given by name and many values.
$typed = function (int $a, ?string $b = null, ...$rest): string {
    return $a . $b . '/' . count($rest);
};
echo $typed('5'), ' ', $typed(1, 'b', 3, 4), ' ', $typed(b: 'named', a: 2), ' ', $typed(...[7, 'x', 1]), "\n";
echo call_user_func($typed, 9), call_user_func_array($typed, [1, 'c']), "\n";

// `&` parameters and results.
$change = function (&$given) { $given .= '+'; };
$text = 'a';
$change($text);
$change($text);
echo $text, "\n";
$held = 1;
$share = function &() use (&$held) { return $held; };
$shared = &$share();
$shared = 'changed';
echo $held, "\n";

// global in a closure, and a variable by its name.
function use_global()
{
    $inner = function () { global $text; $text .= 'g'; return $text; };
    return $inner() . $inner();
}
echo use_global(), $text, "\n";
$by_name = function ($name) use ($held) { return $$name; };
echo $by_name('held'), "\n";

// Equal only to itself; true; not a string.
$other = function () { return 1; };
$same = $other;
echo $same === $other ? 'same' : 'other', $same == $add ? 'same' : 'other', $other ? 'true' : 'false';
echo isset($other) ? 1 : 0, empty($other) ? 1 : 0, is_callable($other) ? 1 : 0, $other == null ? 1 : 0, "\n";
$other = null;
echo $same(), "\n";

// Mistakes that only warn.
$undefined_taken = function () use ($never_set) { return $never_set === null ? 'null' : 'set'; };
echo $undefined_taken(), "\n";
foreach ($same as $item) {
    echo 'never';
}
echo __LINE__, (function () { return ':' . __LINE__; })(), "\n";

// A loop in a closure, and a closure in a loop.
$loop = function ($count) use ($held) {
    for ($turn = 0, $sum = 0; $turn < $count; $turn++) {
        $sum += $turn * 3;
    }
    return $sum . $held;
};
echo $loop(1000), "\n";
$made_items = [];
for ($turn = 0; $turn < 4; $turn++) {
    $made_items[] = function ($number) use ($turn) { return $number * $turn; };
}
foreach ($made_items as $made_item) {
    echo $made_item(10), ' ';
}
echo "\n";
$total_loop = 0;
for ($turn = 0; $turn < 300; $turn++) {
    $total_loop += (function ($number) use ($turn) { return $number + $turn; })(1);
}
echo $total_loop, "\n";

// Lists of variables and functions, and memory: a closure that is let go
// of takes what it holds with it.
$lister = function ($given) use ($held) {
    static $kept = 5, $empty;
    $local = 2;
    foreach (get_defined_vars() as $name => $value) {
        echo $name, ',';
    }
    return count(get_defined_vars());
};
echo $lister(1), ' ';
foreach (get_defined_functions()['user'] as $name) {
    echo $name, ',';
}
$memory = memory_get_usage();
for ($turn = 0; $turn < 3000; $turn++) {
    $short_lived = function () use ($turn, &$shared_place) { static $list = [1, 2]; return $turn; };
    $short_lived();
}
unset($short_lived);
echo memory_get_usage() - $memory < 5000 ? ' kept none' : ' kept some', "\n";

// Error and shutdown handlers.
set_error_handler(function ($level, $message) use ($held) { echo "[$held $level $message]"; return true; });
echo $not_there, "\n";
$handled = function ($value) { return 'called'; };
set_error_handler(function () { $GLOBALS['handled'] = 'gone'; echo '[changed]'; });
echo $handled($not_there), $handled, "\n";
restore_error_handler();
restore_error_handler();
register_shutdown_function(function ($value) use (&$held) { echo "end $value $held\n"; }, 'one');
$held = 'last';

// Arrow functions take along what `global` and `static` linked.
$linked_total = 3;
function take_static()
{
    static $kept_count = 4, $empty_value;
    $kept_count++;
    $read_kept = fn() => $kept_count . '-' . ($empty_value ?? 'none');
    $kept_count++;

    return $read_kept() . '-' . $kept_count;
}
function take_global()
{
    global $linked_total, $missing_total;
    $read_linked = fn() => fn() => $linked_total . '-' . ($missing_total ?? 'none');
    $linked_total++;

    return $read_linked()();
}
echo take_static(), ' ', take_static(), ' ', take_global(), ' ', take_global(), ' ', $linked_total, "\n";
