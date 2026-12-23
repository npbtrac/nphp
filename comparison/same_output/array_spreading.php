<?php
// `...`: in an array, in a call and for the parameters; `func_get_args` and
// `call_user_func_array`.

function show_list($shown_list)
{
    $joined_text = '';
    foreach ($shown_list as $item_key => $item_value) {
        $joined_text .= ($joined_text === '' ? '' : ', ') . $item_key . ' => ' . describe_value($item_value);
    }
    echo '[', $joined_text, "]\n";
}

function describe_value($shown_item)
{
    if ($shown_item === null) {
        return 'null';
    }
    if ($shown_item === (array) $shown_item) {
        return 'Array(' . count($shown_item) . ')';
    }
    return $shown_item === false ? 'false' : "$shown_item";
}

function list_rest($first_value, ...$rest_items)
{
    echo $first_value, ' of ', func_num_args(), ': ';
    show_list($rest_items);
    return $rest_items;
}

function list_all(...$all_items)
{
    show_list($all_items);
    return count($all_items);
}

function add_pair($left_number, $right_number)
{
    return $left_number + $right_number;
}

// In an array.
$first_list = [1, 2];
$second_list = ['a' => 'x', 5 => 'five', 'b' => 'y'];
show_list([...$first_list, ...$second_list]);
show_list(['a' => 'old', ...$second_list, 'b' => 'new']);
show_list([...$first_list]);
show_list([...$second_list]);
show_list([...[], ...[]]);
show_list([0, ...$first_list, 3, ...$first_list,]);
show_list([-5 => 'low', ...$first_list]);
show_list([...[-5 => 1, 3 => 2]]);
show_list([...['8' => 'eight', '08' => 'text']]);
show_list([7 => 'seven', ...$first_list, 'k' => 'key', ...['k' => 'other key']]);
show_list(array(...$first_list, ...array('z' => 26)));
const WRITTEN_LIST = [...[1, 2], ...['c' => 3]];
show_list(WRITTEN_LIST);
$copied_list = [...$first_list];
$copied_list[] = 'more';
show_list($first_list);
show_list($copied_list);
$copied_list = [...$copied_list, ...$copied_list];
show_list($copied_list);
$holed_list = [1, 2, 3];
unset($holed_list[1]);
show_list([...$holed_list, 'last']);
$popped_list = [1, 2, 3];
unset($popped_list[2]);
$popped_list = [...$popped_list];
$popped_list[] = 'next';
show_list($popped_list);

// Parameters.
list_rest(1);
list_rest(1, 2);
list_rest(1, 2, [3], null, 'five');
echo list_all(), "\n";
echo list_all(1, 2, 3), "\n";

function change_rest($first_value, ...$rest_items)
{
    $rest_items[0] = 'changed';
    $first_value = 'new';
    show_list(func_get_args());
    show_list($rest_items);
}

change_rest(1, 2, 3);

function add_deeply(...$number_items)
{
    if (count($number_items) < 2) {
        return $number_items[0] ?? 0;
    }
    [$first_number, $second_number] = $number_items;
    unset($number_items[0], $number_items[1]);
    return add_deeply($first_number + $second_number, ...$number_items);
}

echo add_deeply(1, 2, 3, 4, 5), ' ', add_deeply(), ' ', add_deeply(9), "\n";

// In a call.
echo add_pair(...[1, 2]), ' ', add_pair(1, ...[5]), ' ', add_pair(...[1], ...[7]), ' ', add_pair(...[1, 2, 3]), "\n";
list_rest(...$first_list);
list_rest('one', ...$first_list, ...$copied_list);
list_rest(...$holed_list);
list_all(...[], ...[]);
list_all(...[5 => 'five', 2 => 'two']);
echo list_all(...$first_list) + list_all(0, ...$first_list), "\n";
echo count(...[$first_list]), ' ', count(...[$first_list, 0]), "\n";
$picked_number = rand(...[3, 3]);
echo $picked_number, "\n";
$function_name = 'add_pair';
echo $function_name(...[20, 2]), ' ', $function_name(20, ...[3]), "\n";
echo call_user_func(...['add_pair', 1, 2]), ' ', call_user_func('add_pair', ...[4, 5]), "\n";
echo call_user_func($function_name, ...$first_list), "\n";

// By an array.
echo call_user_func_array('add_pair', [1, 2]), ' ', call_user_func_array($function_name, [4 => 1, 2 => 9]), "\n";
echo call_user_func_array('list_all', []), "\n";
echo call_user_func_array('count', [[1, 2, 3]]), "\n";
echo call_user_func_array('call_user_func', ['add_pair', 3, 4]), "\n";
echo call_user_func_array('call_user_func_array', ['add_pair', [5, 6]]), "\n";
echo call_user_func('call_user_func_array', 'add_pair', [7, 8]), "\n";
$array_caller = 'call_user_func_array';
echo $array_caller('add_pair', [9, 10]), ' ', $array_caller(...['add_pair', [11, 12]]), "\n";
$kept_values = ['v', 'w'];
call_user_func_array('change_rest', $kept_values);
show_list($kept_values);

// All the values.
function list_given($first_value)
{
    return func_get_args();
}

show_list(list_given(1));
show_list(list_given(1, 'b', [3]));
show_list(list_given(...$second_list = [1, 2, 3]));

function list_changed($first_value, $second_value)
{
    $first_value = 'changed';
    unset($second_value);
    $given_items = func_get_args();
    $given_items[] = 'own';
    return $given_items;
}

show_list(list_changed('a', 'b', 'c', 'd'));

function count_given()
{
    $total_count = 0;
    foreach (func_get_args() as $given_item) {
        $total_count += $given_item;
    }
    return $total_count + count(func_get_args());
}

echo count_given(), ' ', count_given(1, 2, 3), "\n";

// With warnings.
echo describe_value(add_pair(...[1, $never_set ?? 2])), "\n";
show_list([...$first_list, $never_set]);
eval('show_list([...[1], ...$first_list]); list_rest(...[1, 2, 3]); echo add_pair(...[1, 2]), "\n";');
eval('function list_evaluated(...$given_items) { return func_get_args(); } show_list(list_evaluated(...[1, 2]));');
show_list(list_evaluated('from', ...['the', 'script']));
