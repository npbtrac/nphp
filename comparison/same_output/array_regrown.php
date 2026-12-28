<?php
// An array written again over one that was added to since: with keys and
// without, with another variable holding the old one, with its own
// pointer moved, and with some of its keys taken out.
function show_items(array $items): void
{
    foreach ($items as $key => $value) {
        echo $key === (string) $key ? "'$key'" : $key, '=>', $value === (array) $value ? 'array' : $value, ' ';
    }
    echo '| ', count($items), ' ', key($items) ?? 'end', ' ', array_key_last($items), "\n";
}

$kept = [];
for ($turn = 0; $turn < 12; $turn++) {
    $text = 'text' . $turn;
    $row = [$turn, 'name' => $text];
    if ($turn % 4 !== 3) {
        $row[] = $turn * 2;
    }
    if ($turn % 3 === 0) {
        $row['a long name of a key ' . $turn] = $text;
        $row[7] = 'seven';
    }
    echo $row['name'], ' ', $row[1] ?? 'none', ' ', $row[7] ?? 'none', ' ', isset($row['a long name of a key 0']) ? 'yes' : 'no', ' ';
    show_items($row);
    if ($turn === 4) {
        $kept = $row;
    }
    if ($turn === 6) {
        next($row);
        next($row);
    }
    if ($turn === 7) {
        unset($row['name']);
        $row[] = 'after';
        $row['name'] = 'again';
    }
    if ($turn === 8) {
        unset($row[1]);
    }
    $list = [$turn, $text];
    $list[] = 'third';
    if ($turn % 5 === 1) {
        $list[5] = 'far';
    }
    if ($turn % 5 === 2) {
        unset($list[2]);
        $list[] = 'fourth';
    }
    if ($turn % 5 === 3) {
        $list['key'] = [$turn];
    }
    show_items($list);
    $words = ['first' => 'a', 'second' => $text];
    $words['third'] = 'c';
    $words['turn' . $turn] = $row;
    if ($turn === 5) {
        foreach ($words as $word_key => &$word) {
            if ($word_key === 'first') {
                $word = 'changed';
            }
        }
        unset($word);
    }
    show_items($words);
    $words[] = 'zero';
    echo array_key_last($words), "\n";
}
show_items($kept);
