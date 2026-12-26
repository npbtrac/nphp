<?php
// `static $name = <value>;` (epic 19, story 4): a variable that keeps its
// value between the calls of its function.

function describe_value($value)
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
            $text .= $key . '=>' . describe_value($item) . ',';
        }
        return $text . ']';
    }
    if ($value === (string) $value) {
        return '"' . $value . '"';
    }
    return ($value === (int) $value ? 'int ' : 'float ') . $value;
}

function show_line($label, $value)
{
    echo $label, ' ', describe_value($value), "\n";
}

function count_calls()
{
    static $count = 0;
    return ++$count;
}
show_line('calls', [count_calls(), count_calls(), count_calls() * 10]);
$sum = 0;
for ($turn = 0; $turn < 200; $turn++) {
    $sum += count_calls();
}
show_line('sum', $sum);

// Every kind of first value.
function keep_kinds($turn)
{
    static $none, $yes = true, $number = -3, $float = 1.5, $text = 'a', $list = [1, 'k' => [2, null]];
    static $sum = 2 * 3 + 1, $joined = 'a' . 'b', $constant = PHP_INT_MAX;
    $none = $none === null ? 'was null' : $none . '.';
    $yes = !$yes;
    $number--;
    $float *= 2;
    $text .= $turn;
    $list['k'][] = $turn;
    $list[] = $text;
    $sum += $turn;
    $joined .= $sum;
    return [$none, $yes, $number, $float, $text, $list, $sum, $joined, $constant];
}
show_line('kinds', keep_kinds(1));
show_line('kinds', keep_kinds(2));
show_line('kinds', keep_kinds(3));

// A first value worked out when the declaration first runs, once.
function find_start($value)
{
    echo 'worked out ', describe_value($value), "\n";
    return $value;
}
function start_worked($given)
{
    static $worked = find_start($given) . '!', $nothing = find_start(null);
    $worked .= '?';
    return $worked . describe_value($nothing);
}
show_line('worked', start_worked('one'));
show_line('worked', start_worked('two'));

// In a function that calls itself, one variable for all the calls.
function go_down($depth)
{
    static $deepest = 0, $trace = '';
    $deepest = $depth > $deepest ? $depth : $deepest;
    $trace .= $depth;
    if ($depth < 3) {
        go_down($depth + 1);
    }
    $trace .= '<';
    return $trace . $deepest;
}
show_line('down', go_down(0));
show_line('down', go_down(2));
function start_nested($depth)
{
    static $value = $depth > 0 ? start_nested($depth - 1) + 1 : 100;
    echo '[', $depth, ':', $value, ']';
    $value++;
    return $value;
}
show_line('nested', start_nested(3));
show_line('nested', start_nested(0));

// In a loop the declaration starts it only once.
function link_in_loop()
{
    $text = '';
    for ($turn = 0; $turn < 3; $turn++) {
        static $kept = 10;
        $text .= $kept++ . ' ';
    }
    return $text;
}
show_line('loop', link_in_loop() . link_in_loop());

// Used before its declaration, and in one branch only.
function link_later($value)
{
    $seen = $value;
    static $value = 'kept';
    $seen .= '|' . $value;
    $value .= '+';
    return $seen;
}
show_line('later', link_later('one') . ' ' . link_later('two'));
function link_sometimes($is_linked)
{
    if ($is_linked) {
        static $branch = 1;
    }
    $branch = ($branch ?? 0) + 1;
    return $branch;
}
show_line('branch', [link_sometimes(true), link_sometimes(false), link_sometimes(true)]);

// `unset` ends the name of this call only.
function forget_name()
{
    static $kept = 1;
    $kept++;
    $seen = $kept;
    unset($kept);
    return [$seen, isset($kept)];
}
forget_name();
show_line('forget', forget_name());

// A reference to another variable is not kept; one to it is good while
// the call runs.
function keep_reference()
{
    static $kept;
    $other = 'other';
    $seen = $kept === null;
    $kept = &$other;
    return $seen;
}
show_line('reference', [keep_reference(), keep_reference()]);
function change_by_reference()
{
    static $kept = ['a'];
    $name = &$kept;
    $name[] = count($kept);
    foreach ($kept as &$item) {
        $item .= '.';
    }
    unset($item);
    return $kept;
}
change_by_reference();
show_line('changed', change_by_reference());
function &give_kept()
{
    static $kept = 'start';
    echo $kept, "\n";
    return $kept;
}
$given = &give_kept();
$given .= ' changed';
give_kept();
$copied = give_kept();
$copied .= ' not kept';
give_kept();

// By a name in a string, and all at once.
function name_kept()
{
    static $first = 1, $second = 2;
    $name = 'first';
    $$name++;
    $seen = compact('first', 'second');
    $second += $first;
    return [$seen, get_defined_vars()['second']];
}
name_kept();
show_line('named', name_kept());

// The same name in two functions, and the script's variable beside it.
function keep_one()
{
    static $shared_name = 1;
    return $shared_name *= 2;
}
function keep_two()
{
    static $shared_name = 'x';
    return $shared_name .= 'y';
}
$shared_name = 'own';
show_line('names', keep_one() . keep_two() . keep_one() . keep_two() . $shared_name);

// Changed in the middle of a statement.
function raise_kept($is_inner)
{
    static $kept = 1;
    if ($is_inner) {
        return $kept += 10;
    }
    $sum = $kept + raise_kept(true);
    $sum .= '|' . $kept . raise_kept(true) . $kept;
    $list = [$kept => raise_kept(true)];
    $list[$kept] = raise_kept(true);
    return [$sum, $list];
}
show_line('middle', raise_kept(false));

// At the top of a file, where it is the script's variable.
for ($turn = 0; $turn < 3; $turn++) {
    static $top = 5;
    $top++;
    echo $top, ' ';
}
show_line('top', $GLOBALS['top']);

// `global` and `static` of one name.
function both_links()
{
    static $both = 'static';
    $seen = $both;
    $both .= '1';
    global $both;
    $seen .= '|' . describe_value($both);
    $both .= 'g';
    return $seen;
}
show_line('both', both_links() . ' ' . both_links());
show_line('both', $both);

// A list that is walked while it grows, and a copy of it.
function grow_list($item)
{
    static $grown = [];
    $grown[] = $item;
    $sum = 0;
    foreach ($grown as $number) {
        $grown[] = $number;
        $sum += $number;
        if (count($grown) > 40) {
            break;
        }
    }
    return [$sum, count($grown)];
}
grow_list(1);
grow_list(2);
show_line('grown', grow_list(3));
function share_list($is_read)
{
    static $list = [1, 2];
    if ($is_read) {
        return $list;
    }
    $list[] = count($list);
}
$before = share_list(true);
share_list(false);
$before[] = 'mine';
show_line('copies', [$before, share_list(true)]);

function keep_after_end()
{
    static $kept = 'end';
    $kept .= '!';
    echo $kept, "\n";
}
register_shutdown_function('keep_after_end');
register_shutdown_function('keep_after_end');
keep_after_end();
