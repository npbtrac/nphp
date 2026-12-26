<?php
// Values given to parameters by reference: what a call gives comes with
// PHP's notice, and names say which parameter a value is for.
function show_notice($level, $text, $file, $line)
{
    echo "[$level] $text, line $line\n";
    return true;
}
set_error_handler('show_notice');
function add_mark(&$first, $second = 1, &$third = 2)
{
    $first .= 'x';
    $third++;
    return "$first $second $third\n";
}
function make_number()
{
    return 5;
}
function count_own()
{
    return add_mark(func_get_arg(0));
}
$one = 1;
$two = 3;
echo add_mark(make_number());
echo add_mark(@make_number(), 4);
echo add_mark(
    $one,
    2,
    make_number()
);
echo add_mark(add_mark($one)), $one, "\n";
echo add_mark(rand(3, 3)), add_mark(function_exists('rand')), add_mark(call_user_func('make_number'));
echo count_own(8);
echo add_mark(($one)), $one, "\n";
echo add_mark(third: $two, first: $one), $one, $two, "\n";
echo add_mark(second: 1, first: make_number());
echo add_mark($one, third: $new), $new, "\n";
echo add_mark(first: $one, second: $one .= 'm', third: $two), $one, $two, "\n";
echo add_mark(second: $two, first: $two), $two, "\n";
// Nothing of a call's value is left once the function is done.
function make_list()
{
    return [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
}
function add_item(array &$list, &$total = 0)
{
    $list[] = 17;
    $total += count($list);
}
$total = 0;
set_error_handler(null);
error_reporting(0);
for ($count = 0; $count < 200000; $count++) {
    add_item(total: $total, list: make_list());
}
echo $total, "\n";
