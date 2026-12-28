<?php
// Tables made by array_count_values, and then everything that searches or
// changes them: their index is made only when it is needed.
function show($label, $table) {
    $text = '';
    foreach ($table as $key => $value) {
        $text .= ('' . $key === $key ? "'" : '') . $key . '=>' . ($key === 'nested' ? 'array' : $value) . ' ';
    }
    echo $label, ': ', count($table), ' ', $text, "\n";
}
function make_list($count, $is_text, $first) {
    $list = [];
    for ($i = 0; $i < $count; $i++) {
        $list[] = $is_text ? 'k' . ($first + $i * 7 % $count) : $first + $i * 7 % $count;
        $list[] = $is_text ? 'k' . ($first + $i % 3) : $first + $i % 3;
    }
    return $list;
}
foreach ([1, 2, 3, 4, 5, 6, 9, 10, 11, 20, 21, 22, 40, 42, 43, 60, 85, 86, 100, 127] as $count) {
    foreach ([false, true] as $is_text) {
        $list = make_list($count, $is_text, 5);
        $prefix = $is_text ? 'k' : '';
        $table = array_count_values($list);
        show("made $count", $table);
        // Searches that find nothing, and those that do.
        $hits = 0;
        for ($i = 0; $i < $count + 12; $i++) {
            $hits += isset($table[$prefix . $i]) ? $table[$prefix . $i] : 1000;
        }
        echo $hits, "\n";
        // A new key first, with nothing searched before.
        $table = array_count_values($list);
        $table[$prefix . '999'] = 'new';
        $table[$prefix . '6'] = 'old';
        show('added', $table);
        // Taken out first, with nothing searched before: each end, the middle.
        $table = array_count_values($list);
        unset($table[$prefix . '5']);
        show('no first', $table);
        $table = array_count_values($list);
        $last_key = array_key_last($table);
        unset($table[$last_key]);
        show('no last', $table);
        $table[$last_key] = 'back';
        show('back', $table);
        $table = array_count_values($list);
        foreach ($table as $key => $value) {
            if ($value % 2 == 1) {
                unset($table[$key]);
            }
        }
        show('no odd', $table);
        $table[$prefix . '5']  = 1;
        $table[$prefix . '777'] = 2;
        show('more', $table);
        // Copies: the other one changes.
        $table = array_count_values($list);
        $copy = $table;
        $copy[$prefix . '7'] = 'copy';
        $copy['x'] = 'copy';
        unset($copy[$prefix . '5']);
        show('copy', $copy);
        show('kept', $table);
        $other = $table;
        $table[] = 'end';
        show('end', $table);
        echo $other == array_count_values($list) ? 'same' : 'differs', ' ';
        echo $other === array_count_values($list) ? 'same' : 'differs', ' ';
        echo $other == $copy ? 'same' : 'differs', "\n";
        // It grows by many.
        $table = array_count_values($list);
        for ($i = 0; $i < 60; $i++) {
            $table[$prefix . (1000 + $i * 3)] = $i;
        }
        $sum = 0;
        for ($i = 0; $i < 60; $i++) {
            $sum += $table[$prefix . (1000 + $i * 3)];
        }
        echo count($table), ' ', $sum, ' ', $table[$prefix . '5'], "\n";
        // References, nested arrays, a union, functions on it.
        $table = array_count_values($list);
        $reference = &$table[$prefix . '5'];
        $reference = 'changed';
        unset($reference);
        $table['nested']['deep'] = 1;
        $table['nested']['deep'] ??= 2;
        show('reference', $table);
        echo $table['nested']['deep'], "\n";
        $table = array_count_values($list);
        foreach ($table as $key => &$count_value) {
            $count_value *= 2;
            if ($count_value == 2) {
                $table[$key . '0'] = 2.5;
                break;
            }
        }
        unset($count_value);
        show('walked', $table);
        $table = array_count_values($list);
        show('union', $table + [$prefix . '5' => 'other', 'more' => 'other']);
        show('union', ['more' => 'other', $prefix . '6' => 'other'] + $table);
        $table = array_count_values($list);
        echo array_key_exists($prefix . '5', $table) ? 'yes' : 'no', ' ';
        $table = array_count_values($list);
        echo array_key_exists($prefix . '4', $table) ? 'yes' : 'no', ' ';
        echo array_key_exists('absent', $table) ? 'yes' : 'no', ' ', $table['absent'] ?? 'none', "\n";
        $table = array_count_values($list);
        $table[$prefix . '5']++;
        $table[$prefix . '4'] = ($table[$prefix . '4'] ?? 0) + 1;
        $table[$prefix . '4'] += 5;
        show('counted', $table);
        [$prefix . '5' => $taken] = array_count_values($list);
        echo $taken, "\n";
    }
}
// In the block of a table with more room, whose index is another.
for ($count = 60; $count < 190; $count += 13) {
    $table = [];
    for ($i = 0; $i < 171; $i++) {
        $table['r' . $i] = $i;
        if ($i >= $count && $i % 2) {
            unset($table['r' . $i]);
        }
    }
    $table = array_count_values(make_list($count, true, 1));
    $table = array_count_values(make_list($count + 9, true, 1));
    $table = array_count_values(make_list($count - 4, true, 1));
    echo count($table), ' ', $table['k1'], ' ', $table['k3'] ?? 'none', ' ', $table['k' . $count] ?? 'none', ' ';
    $table['z'] = 1;
    unset($table['k1']);
    echo count($table), ' ', isset($table['k1']) ? 'yes' : 'no', ' ', $table['z'], "\n";
}
