<?php
// The same functions on what the other scripts have not: values that end
// where the quick ways end.
function show($label, $list) {
    $text = '';
    foreach ($list as $key => $value) {
        $text .= ('' . $key === $key ? "'" : '') . $key . '=>' . $value . ' ';
    }
    echo $label, ': ', count($list), ' ', $text, "\n";
}
// Counts: negative numbers, far apart ones, many keys, strings of 7 bytes.
foreach ([3, 4, 5, 8, 21, 41, 42, 43, 44, 85, 86, 130, 300] as $count) {
    $numbers = [];
    $far = [];
    $words = [];
    $mixed = [];
    for ($i = 0; $i < $count * 2; $i++) {
        $numbers[] = $i % $count - 20;
        $far[] = ($i % $count) * 1000003;
        $words[] = 'key' . (1000 + $i % $count);
        $mixed[] = $i % 3 == 0 ? $i % $count : 'w' . $i % $count;
    }
    show('numbers', array_count_values($numbers));
    show('far', array_count_values($far));
    show('words', array_count_values($words));
    show('mixed', array_count_values($mixed));
    $words[] = '12';
    $words[] = 'a longer key than eight';
    $words[] = '';
    show('others', array_count_values($words));
}
// Joined keys: short, long and negative numbers.
$table = [];
foreach ([0, 9, 10, 99, 100, 999, 1000, 9999, 10000, 123456, -1, -9, -10, -999, -1000, -12345, PHP_INT_MAX, PHP_INT_MIN] as $number) {
    $table['n' . $number] = $number;
    $table['item' . $number] = 'i' . $number;
}
for ($i = -12; $i < 1002; $i++) {
    if (isset($table['n' . $i])) {
        echo $i, '=', $table['n' . $i], ' ';
    }
    if (isset($table['item' . $i])) {
        echo $table['item' . $i], ' ';
    }
}
foreach ([9999, 10000, 123456, -999, -1000, -12345, PHP_INT_MAX, PHP_INT_MIN, 5] as $number) {
    echo $table['n' . $number] ?? 'none', ' ', $table['item' . $number] ?? 'none', "\n";
}
// A column that keeps what the variable had when it can't be made.
$rows = [['id' => 1, 'size' => 2.5], ['id' => 2], ['size' => 'x', 'id' => 'k'], 5, ['id' => null, 'size' => true]];
$column = [1, 2, 3];
for ($i = 0; $i < 3; $i++) {
    $column = array_column($rows, 'size');
    show('column', $column);
    $column = array_column($rows, 'size', 'id');
    show('column', $column);
    $column = array_column($rows, null, 'size');
    echo count($column), "\n";
    $column = array_column($rows, 'none');
    show('column', $column);
}
// Tables with a value that has a block, written over again and again.
$total = 0;
for ($i = 0; $i < 30; $i++) {
    $name = 'name ' . $i;
    $inner = [$i, $i + 1];
    $row = ['k' . $i => $name, 'list' => $inner, $i => $name . '!'];
    $copy = $row;
    $inner[] = 5;
    $name .= '?';
    $row = ['k' . $i => $row['k' . $i], 'list' => $copy['list'], 3 => $name];
    echo $row['k' . $i], ' ', count($row['list']), ' ', $row[3], ' ', $copy[$i], ' ', count($inner), "\n";
}
