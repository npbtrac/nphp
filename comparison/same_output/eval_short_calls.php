<?php
// Short functions called across eval many times: the first call of each
// text reads it, those after it run with no interpreter when the values
// allow it. Every other value has to give the same as an interpreter does.
function show($v) {
    if ($v > 'zzzz') {
        echo '[';
        foreach ($v as $k => $i) {
            echo $k, '=>';
            show($i);
            echo ',';
        }
        echo ']';
    } else {
        echo $v ?? 'null';
        echo ' ';
    }
}
eval('
    function add_to(&$total, $added) { $total += $added; }
    function count_up(&$a, &$b) { $a++; $b += $a; $a = $b - 1; return $a * 2; }
    function give_sum($a, $b) { $a += 1; return $a + $b; }
    function give_larger($a, $b) { if ($a > $b) { return $a; } return $b; }
    function typed_sum(int $a, int &$b): int { $b = $b + $a; return $b; }
    function &pick_item(&$list, $key) { return $list[$key]; }
    function &pick_first(array &$list) { return $list[0]; }
    function &pick_typed(array &$list, string $key) { return $list[$key]; }
    function give_nothing(&$a) { $a = 7; }
');
function own_add(&$total, $added) { $total += $added; }
function own_sum($a, $b = 5) { return $a + $b; }
function own_typed(int $a): int { return $a + 1; }
function own_text($a) { return $a . '!'; }

echo "values of other types:\n";
$given_values = [1, -5, 2.5, PHP_INT_MAX, '12', '1.5', true, null, 3, 4];
foreach ($given_values as $given_value) {
    $total = 10;
    add_to($total, $given_value);
    show($total);
    add_to($given_value, 1);
    show($given_value);
    show(give_sum($given_value, 1));
    show(give_larger($given_value, 3));
    echo "\n";
}

echo "one variable twice, and variables that share a value:\n";
for ($i = 0; $i < 4; $i++) {
    $a = $i;
    $b = 100;
    show(count_up($a, $b));
    show($a);
    show($b);
    show(count_up($a, $a));
    show($a);
    $c = &$b;
    show(count_up($b, $c));
    show($c);
    $before = $a;
    add_to($a, $a);
    show($a);
    show($before);
    unset($c);
    echo "\n";
}

echo "past the largest number:\n";
for ($i = 0; $i < 3; $i++) {
    $a = PHP_INT_MAX - 1;
    add_to($a, $i);
    show($a);
    $b = PHP_INT_MAX - 1;
    $c = 1;
    show(count_up($c, $b));
    show($b);
    show($c);
    echo "\n";
}

echo "typed:\n";
foreach ([1, '2', 3.0, true] as $given_value) {
    $b = 5;
    show(typed_sum($given_value, $b));
    show($b);
    $b = '6';
    show(typed_sum($given_value, $b));
    show($b);
    echo "\n";
}

echo "more values than parameters:\n";
for ($i = 0; $i < 3; $i++) {
    show(give_sum($i, 2, 3, 4));
    $a = $i;
    add_to($a, 1, $b, 'more');
    show($a);
}
echo "\n";

echo "a value more, and a variable of the function that has none:\n";
eval('
    function read_own($a) { return $own - $a; }
    function read_own_key($a) { return $a[$own]; }
    function &pick_own_key(&$a) { return $a[$own]; }
    function change_own(&$a) { $own += $a; $a = $own; }
');
for ($i = 0; $i < 3; $i++) {
    show(read_own($i, 100));
    show(read_own_key([5, '' => 6], 0));
    $list = [7, '' => $i];
    $key = 0;
    $item = &pick_own_key($list, $key);
    $item = 'changed';
    unset($item);
    show($list);
    $a = $i;
    change_own($a, 50);
    show($a);
}
echo "\n";

echo "elements:\n";
for ($i = 0; $i < 4; $i++) {
    $list = [10, 'k' => 20, '5' => 30, 'deep' => [1, 2]];
    $copy = $list;
    foreach ([0, 'k', '5', 5, 'new', '05', 1.0, true] as $key) {
        $item = &pick_item($list, $key);
        $item = [$i, $key];
        unset($item);
    }
    $item = &pick_item($list, 'deep');
    $item[] = $i;
    unset($item);
    show(pick_item($list, 'deep'));
    show($list);
    show($copy);
    $item = &pick_first($copy);
    $item++;
    unset($item);
    $item = &pick_typed($copy, 'k');
    $item .= 'x';
    show($copy);
    unset($item);
    $empty = null;
    $item = &pick_item($empty, 'made');
    $item = $i;
    unset($item);
    show($empty);
    echo "\n";
}

echo "code of eval that is one call:\n";
$total = 0;
$added = 3;
$key = 'k';
$left = null;
for ($i = 0; $i < 4; $i++) {
    show(eval('own_add($total, $added);'));
    show(eval('return own_sum($added, 7);'));
    show(eval('return own_sum($added);'));
    show(eval('$left = own_sum($i, $total);'));
    show($left);
    show(eval('return own_typed(\'4\');'));
    show(eval('return own_text($key);'));
    show(eval('$left = own_text(\'a\');'));
    show($left);
    show(eval('add_to($total, 1000);'));
    show(eval('return give_sum($total, $i);'));
    show(eval('return pick_item($list, $key);'));
    show(eval("return own_sum($i, " . ($i * 2) . ");"));
    show(eval("own_add(\$total, $i);"));
    show($total);
    echo "\n";
}

echo "code of eval that is steps on numbers:\n";
$a = 5;
$b = &$added;
foreach ([1, 2.5, '7', PHP_INT_MAX, 1, 2] as $given_value) {
    eval('$a += $given_value; $given_value = $a;');
    show($a);
    show($given_value);
    show(eval('return $a * 2 - 1;'));
    eval('$b = $b + 1; $b++;');
    show($added);
    show(eval('if ($added > 10) { return 1; } $made = 4; return $made;'));
    echo "\n";
}

function inside_function($n) {
    $total = $n;
    static $kept = 0;
    global $a;
    $a = $n;
    for ($i = 0; $i < 3; $i++) {
        eval('own_add($total, $i); own_add($total, 1);');
        eval('own_add($kept, 2);');
        eval('own_add($a, $i);');
        eval('$kept += 1;');
        add_to($a, 1);
        add_to($kept, 10);
        show($total);
        show($kept);
        show($a);
    }
    echo "\n";
}
echo "in a function:\n";
inside_function(1);
inside_function(20);
show($a);
echo "\n";

echo "warnings and an error handler:\n";
for ($i = 0; $i < 3; $i++) {
    eval('own_add($total, $missing);');
    eval('own_add($made_there, 1);');
    show($made_there);
    unset($made_there);
    add_to($never, 4);
    show($never);
    unset($never);
    add_to($total, $missing);
    $list = [];
    show(give_sum('5 apples', 1));
    show(eval('return own_typed(2.0);'));
    echo "\n";
}
set_error_handler(function ($level, $message, $file, $line) {
    global $total, $missing;
    echo '{', $level, ': ', $message, '} ';
    $total = 1;
    add_to($total, 5);
    return true;
});
for ($i = 0; $i < 3; $i++) {
    $total = 50;
    eval('own_add($total, $missing);');
    show($total);
    add_to($total, $missing);
    show($total);
    show(give_sum('6 pears', 1));
    show(eval('return own_typed(3.5);'));
    echo "\n";
}
restore_error_handler();

echo "eval in a function called by eval:\n";
function call_again($n) {
    if ($n > 0) {
        return eval('return call_again($n - 1);') + eval('return own_sum($n, 1);');
    }
    return 0;
}
for ($i = 0; $i < 4; $i++) {
    show(eval('return call_again($i);'));
}
echo "\n";

echo "then too few values:\n";
for ($i = 0; $i < 3; $i++) {
    if ($i === 2) {
        give_sum(1);
    }
    show(give_sum(1, $i));
}
