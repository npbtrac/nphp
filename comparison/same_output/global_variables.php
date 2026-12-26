<?php
// `global $name;` (epic 19, story 4): a variable of a function that is the
// script's own.

function describe_value($value)
{
    if ($value === null) {
        return 'null';
    }
    if ($value === true) {
        return 'true';
    }
    if ($value === false) {
        return 'false';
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

// The whole function uses the script's variable.
function add_total($amount)
{
    global $total;
    $total += $amount;
    return $total;
}
$total = 5;
show_line('total', add_total(3) + add_total(4));
show_line('total', $total);

// It is there from then on, as null, and reading it warns of nothing.
function make_missing()
{
    global $missing;
    return $missing;
}
show_line('missing', make_missing());
show_line('is there', isset($GLOBALS['missing']));
foreach ($GLOBALS as $name => $value) {
    if ($name === 'missing' || $name === 'total') {
        show_line($name, $value);
    }
}

// Several names, each kind of value and each way to change one.
function change_many($turn)
{
    global $text, $list, $number, $flag;
    $text .= $turn . ';';
    $list[] = $turn;
    $list['last'][$turn] = $text;
    $number++;
    --$number;
    $number *= 1.5;
    $flag = !$flag;
    $number ??= 7;
    unset($list['last'][$turn - 1]);
    return isset($list['last'][$turn], $text) && empty($list['none']);
}
$text = 'a';
$number = 2;
for ($turn = 0; $turn < 4; $turn++) {
    show_line('changed', change_many($turn));
}
show_line('text', $text);
show_line('list', $list);
show_line('number', $number);
show_line('flag', $flag);

// `unset` ends the function's name for it, not the script's variable.
function forget_name()
{
    global $kept_value;
    $kept_value = 'changed';
    unset($kept_value);
    $was_set = isset($kept_value);
    $kept_value = 'local';
    return $was_set;
}
$kept_value = 'first';
show_line('was set', forget_name());
show_line('kept', $kept_value);

// The name was used before: from the statement on it is the other one.
function change_name($value)
{
    $seen = $value;
    $own = 'own';
    global $value, $own;
    $seen .= '|' . $value . '|' . describe_value($own);
    $own = 'given';
    return $seen;
}
$value = 'outside';
show_line('seen', change_name('argument'));
show_line('own', $own);

// Only one branch has it.
function link_sometimes($is_linked)
{
    if ($is_linked) {
        global $branch_value;
    }
    $branch_value = ($branch_value ?? 0) + 1;
    return $branch_value;
}
show_line('branch', link_sometimes(true));
show_line('branch', link_sometimes(false));
show_line('branch', link_sometimes(true));
show_line('branch', $branch_value);

// In a loop, and twice.
function link_often()
{
    for ($turn = 0; $turn < 3; $turn++) {
        global $often;
        $often = $often . $turn;
        global $often;
    }
    return $often;
}
show_line('often', link_often() . link_often());

// With references: only the function's name moves.
function move_name()
{
    global $left, $right;
    $left = &$right;
    $left = 'both';
}
$left = 'left';
$right = 'right';
move_name();
show_line('left', $left . ' ' . $right);

function give_to(&$target)
{
    $target .= '+';
}
function pass_on()
{
    global $passed;
    give_to($passed);
    $other = &$passed;
    $other .= '!';
}
pass_on();
pass_on();
show_line('passed', $passed);

function walk_items()
{
    global $walked;
    foreach ($walked as $key => $item) {
        $walked[$key] = $item * 2;
        $walked[] = $item;
    }
    foreach ($walked as &$item) {
        $item++;
    }
    return count($walked);
}
$walked = [1, 2, 3];
show_line('count', walk_items());
show_line('walked', $walked);

// What runs in the middle of a statement changes it too.
function raise_step()
{
    global $step;
    $step = $step + 10;
    return $step;
}
function use_step()
{
    global $step;
    $sum = $step + raise_step();
    $sum .= '|' . $step . raise_step() . $step;
    $list = [$step, raise_step(), $step];
    $list[$step] = raise_step();
    return [$sum, $list, $step . '', $step === raise_step()];
}
$step = 1;
show_line('steps', use_step());
show_line('step', $step + raise_step());
show_line('step', [$step => raise_step()]);

// The script's own code between the calls sees each change.
for ($turn = 0; $turn < 3; $turn++) {
    $total = $turn * 100;
    add_total(1);
    $total .= 'x';
    show_line('total', $total);
    $total = 1;
}
$copy = $list;
change_many(9);
show_line('copy', count($copy) . ' ' . count($list));

// `$GLOBALS` and `global` name the same variables.
function mix_names()
{
    global $mixed;
    $mixed = 1;
    $GLOBALS['mixed'] += 5;
    $seen = $mixed;
    $GLOBALS['mixed'] = 'text';
    return $seen . $mixed;
}
show_line('mixed', mix_names());

function drop_global()
{
    global $dropped;
    $dropped = 'value';
    unset($GLOBALS['dropped']);
    $seen = isset($dropped);
    $dropped = 'later';
    return $seen;
}
show_line('dropped', drop_global());
show_line('dropped', isset($dropped));

// By a name in a string, and all at once.
function name_them()
{
    global $named_one, $named_two;
    $name = 'named_one';
    $$name = 'one';
    ['named_two' => $named_two] = ['named_two' => 'two'];
    return compact('named_one', 'named_two');
}
show_line('names', name_them());
show_line('names', $named_one . $named_two);

function collect_them()
{
    global $collected;
    $collected = 3;
    $all_items = get_defined_vars();
    $collected = 4;
    return $all_items;
}
show_line('collected', collect_them());

// In a function that calls itself.
function count_down($depth)
{
    global $trace;
    $trace .= $depth;
    if ($depth > 0) {
        count_down($depth - 1);
    }
    $trace .= '-' . $depth;
}
count_down(3);
show_line('trace', $trace);

// At the top of the file it is the variable itself.
global $total, $created_here;
show_line('created', isset($GLOBALS['total']) && !isset($created_here));
show_line('created', $created_here);

// A function that runs when the script ends.
function say_goodbye()
{
    global $total;
    show_line('goodbye', $total);
}
register_shutdown_function('say_goodbye');
$total = 'last';

function return_early($is_early)
{
    if ($is_early) {
        return 'early';
    }
    global $late;
    $late = 'late';
    return $late;
}
show_line('early', return_early(true) . (isset($late) ? 'set' : 'unset'));
show_line('early', return_early(false) . (isset($late) ? 'set' : 'unset'));
