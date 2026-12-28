<?php
// Small functions that keep a reference to what they were given, or make
// their parameter another reference: their caller's variable needs a
// reference too, wherever they are called.
function keep_item(&$given_value)
{
    global $kept_list;
    $kept_list[] = &$given_value;
}

function count_items(&$given_value)
{
    static $own_list;
    $own_list[] = &$given_value;
    return count($own_list);
}

function raise_item(&$given_value)
{
    $local_list = ['other' => 1];
    $local_list['given'] = &$given_value;
    $local_list['given']++;
}

function enter_item(&$given_value)
{
    $given_value = &$given_value['inner'];
    $given_value = 2;
}

function read_item(&$given_value, $given_list)
{
    $given_value = &$given_list['first'];
    $given_value .= '!';
    return $given_value;
}

function keep_default(&$given_value = 7)
{
    $local_list[0] = &$given_value;
    $local_list[0] += 1;
    return $given_value;
}

function keep_both(&$first_value, &$second_value)
{
    $first_value[0] = &$second_value;
}

function keep_nested(&$given_value)
{
    keep_item($given_value);
    raise_item($given_value);
}

function count_calls(&$given_value)
{
    static $given_value = 5;
    return ++$given_value;
}

function walk_over(&$given_value, $walked_list)
{
    foreach ($walked_list as &$given_value) {
        $given_value .= '-';
    }
    return $walked_list[0] . $walked_list[1];
}

function call_inside()
{
    global $kept_list;
    $local_value = 3;
    keep_item($local_value);
    $local_value++;
    raise_item($local_value);
    return $kept_list[count($kept_list) - 1];
}

keep_item($missing_value);
$missing_value = 4;
echo $kept_list[0], "\n";
$kept_list[0] = 5;
echo $missing_value, "\n";

echo count_items($missing_value), count_items($other_value), "\n";

$counted_value = 1;
for ($turn_number = 0; $turn_number < 5; $turn_number++) {
    raise_item($counted_value);
}
echo $counted_value, "\n";

enter_item($entered_list);
echo count($entered_list), $entered_list['inner'], "\n";

$text_value = 'same';
echo read_item($text_value, ['first' => 'read']), $text_value, "\n";

echo keep_default(), keep_default($counted_value), $counted_value, "\n";

keep_both($pair_list, $counted_value);
$counted_value = 'both';
echo $pair_list[0], "\n";

$list_items = [1, 2, 3];
keep_item($list_items[1]);
$list_items[1] = 'element';
echo $kept_list[1], "\n";

keep_nested($nested_value);
echo $nested_value, $kept_list[2], "\n";
echo call_inside(), call_inside(), "\n";

for ($turn_number = 0; $turn_number < 3; $turn_number++) {
    keep_item($turn_value);
    $turn_value = $turn_number;
}
echo $kept_list[5], $kept_list[6], $kept_list[7], "\n";

$raise_name = 'raise_item';
$raise_name($turn_value);
echo $turn_value, "\n";

echo count_calls($counted_value), count_calls($counted_value), $counted_value, "\n";
echo walk_over($counted_value, ['one', 'two']), $counted_value, "\n";
