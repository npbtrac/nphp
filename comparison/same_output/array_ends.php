<?php
// array_first and the others on arrays of every shape, in a loop, in variables.
function show_one($v) {
    if ($v === null) { return 'null'; }
    if ($v === true) { return 'true'; }
    if ($v === false) { return 'false'; }
    if ($v === (array) $v) { return 'array' . count($v); }
    if ($v === (int) $v) { return "int" . $v; }
    if ($v === (float) $v) { return 'float' . $v; }
    return 'text' . $v;
}
function look_ends($given) {
    echo show_one(array_first($given)), ' ', show_one(array_last($given)), ' ', show_one(array_key_first($given)), ' ';
    echo show_one(array_key_last($given)), ' ', show_one(array_is_list($given)), ' ';
    $first = array_first($given); $last = array_last($given);
    $first_key = array_key_first($given); $last_key = array_key_last($given);
    $is_list = array_is_list($given);
    $given['changed'] = 1;
    $given[0] = 'other';
    echo show_one($first), ' ', show_one($last), ' ', show_one($first_key), ' ', show_one($last_key), ' ', show_one($is_list), "\n";
    if (array_is_list($given)) { echo 'list'; }
}
$long = 'a longer text ' . rand(1, 1);
$linked = 5;
for ($turn = 0; $turn < 3; $turn++) {
    $holes = [1, 2, 3, 4]; unset($holes[0]);
    $ends = [1, 2, 3, 4]; unset($ends[3]);
    $emptied = [1, 2]; unset($emptied[0], $emptied[1]);
    $emptied_table = ['a' => 1, 5 => 2]; unset($emptied_table['a'], $emptied_table[5]);
    $refilled = ['a' => 1, 5 => 2]; unset($refilled['a']); $refilled['b'] = $turn;
    $table_ends = ['a' => 1, 5 => 2, 'c' => 3]; unset($table_ends['c']);
    $shifted = [0 => 'a', 1 => 'b', 2 => 'c']; unset($shifted[1]); $shifted[1] = 'again';
    $list_table = ['x' => 0, 0 => 1, 1 => 2]; unset($list_table["x"]);
    $references = [&$linked, 2, &$linked]; $table_references = ['a' => &$linked, 'b' => &$linked];
    $number_references = [3 => &$linked, 4 => 1.5];
    foreach ([[], [1], [$turn, 2.5], [null], [true, false], [$long], [$long, 1], [1, $long], [[1, 2], [3]], [[1], $turn],
        ['a' => 1], ['a' => $long, 'b' => $turn], [0 => $turn], [1 => $turn, 'z' => 0.5], [-5 => null], [0 => 1, 1 => 2, 'x' => 3], [$long => 1, $turn => $long],
        [1 => 'b', 0 => 'a'], [0 => 'a', 2 => 'b'], [PHP_INT_MIN => 1, PHP_INT_MAX => 2], $holes, $ends, $emptied, $emptied_table, $refilled, $table_ends, $shifted, $list_table,
        $references, $table_references, $number_references] as $given) {
        look_ends($given);
    }
    $linked = $turn + 5;
    $total = array_first($references) + array_last($references) + array_key_last($references);
    echo $total, ' ', array_is_list($references) ? 'list' : 'other', ' ', array_key_first($number_references), "\n";
    $linked++;
    $first_list = [$long, [$turn]];
    $taken = array_last($first_list); $taken[] = 9; $text = array_first($first_list); $text .= '!';
    echo count($taken), ' ', count($first_list[1]), ' ', $text, ' ', $first_list[0], "\n";
    $self = [[1, 2], 7]; $self = array_first($self); echo show_one($self), ' ', $self[1], "\n";
    $self = [8, 7]; $self = array_last($self); echo show_one($self), "\n";
}
echo array_first($missing ?? [4]), "\n";
echo array_key_last('no array');
