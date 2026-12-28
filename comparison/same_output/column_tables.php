<?php
// Tables array_column makes with a key for each value: of any number of
// rows, with and without keys that come twice, looked into, written to and
// emptied after. Up to 64 rows with no key twice, nphp makes the table's
// index only when something needs it.

function make_rows($row_count, $first_twice, $second_twice, $has_text) {
    $made_rows = [];
    for ($row_index = 0; $row_index < $row_count; $row_index++) {
        $key_number = $row_index === $second_twice ? $first_twice : $row_index;
        $made_rows[] = [
            'id' => $has_text ? 'k' . $key_number : 3 * $key_number + 5,
            'size' => $row_index * 10,
        ];
    }
    return $made_rows;
}

function print_table($table_name, $given_table) {
    echo $table_name, ' ', count($given_table), ':';
    foreach ($given_table as $table_key => $table_value) {
        echo ' ', $table_key, '=', $table_value;
    }
    echo "\n";
}

function find_key($key_number, $has_text) {
    return $has_text ? 'k' . $key_number : 3 * $key_number + 5;
}

for ($kind_number = 0; $kind_number < 2; $kind_number++) {
    $has_text = $kind_number === 1;
    for ($row_count = 1; $row_count <= 80; $row_count++) {
        $made_rows = make_rows($row_count, -1, -1, $has_text);
        $size_table = array_column($made_rows, 'size', 'id');
        $size_total = 0;
        $missing_count = 0;
        for ($key_number = $row_count + 3; $key_number >= 0; $key_number--) {
            $table_key = find_key($key_number, $has_text);
            if (isset($size_table[$table_key])) {
                $size_total += $size_table[$table_key];
            } else {
                $missing_count++;
            }
        }
        echo $row_count, ' ', $size_total, ' ', $missing_count, ' ', count($size_table), "\n";

        // Written to before anything was looked for.
        $added_table = array_column($made_rows, 'size', 'id');
        $added_table[find_key($row_count - 1, $has_text)] = 'last';
        $added_table[find_key($row_count, $has_text)] = 'new';
        $added_table[] = 'next';
        unset($added_table[find_key(0, $has_text)]);
        $kept_table = array_column($made_rows, 'size', 'id');
        unset($kept_table[find_key($row_count - 1, $has_text)]);
        $kept_table[find_key($row_count - 1, $has_text)] = 'again';
        if ($row_count % 9 === 4) {
            print_table('added', $added_table);
            print_table('kept', $kept_table);
        } else {
            echo count($added_table), ' ', count($kept_table), "\n";
        }
    }

    // A key that comes twice, near and far.
    foreach ([2, 3, 4, 5, 7, 8, 9, 12, 15, 16, 17, 20, 23, 31, 33, 42, 63, 64, 65, 70] as $row_count) {
        foreach ([[0, 1], [0, $row_count - 1], [$row_count - 2, $row_count - 1], [1, $row_count >> 1]] as $twice_keys) {
            $twice_rows = make_rows($row_count, $twice_keys[0], $twice_keys[1], $has_text);
            $twice_table = array_column($twice_rows, 'size', 'id');
            $twice_key = find_key($twice_keys[0], $has_text);
            echo $row_count, ' ', $twice_keys[0], ' ', $twice_keys[1], ' ', count($twice_table), ' ';
            echo $twice_table[$twice_key], ' ', array_key_last($twice_table), ' ', array_sum($twice_table), "\n";
        }
    }

    // Copies of a table nothing was looked for in yet.
    $made_rows = make_rows(20, -1, -1, $has_text);
    $first_table = array_column($made_rows, 'size', 'id');
    $second_table = $first_table;
    $second_table['more'] = 1;
    unset($first_table[find_key(7, $has_text)]);
    print_table('first', $first_table);
    print_table('second', $second_table);
    echo $first_table === $second_table ? 'same' : 'other', "\n";
    echo array_column($made_rows, 'size', 'id') === array_column($made_rows, 'size', 'id') ? 'same' : 'other', "\n";
}

// Keys of both kinds, rows of another form, and rows with no such key.
$mixed_rows = make_rows(10, -1, -1, true);
$mixed_rows[] = ['size' => 'other form', 'id' => 'k3'];
$mixed_rows[] = ['id' => 4, 'size' => 'number'];
$mixed_rows[] = ['id' => 'k20'];
$mixed_rows[] = ['id' => 'k21', 'size' => 'end'];
print_table('mixed', array_column($mixed_rows, 'size', 'id'));
$one_other = make_rows(23, -1, -1, true);
$one_other[21]['id'] = 77;
print_table('one other', array_column($one_other, 'size', 'id'));
$one_other[22]['id'] = 'k0';
print_table('one twice', array_column($one_other, 'size', 'id'));

// Tables of one element, let go of before the next one of the same key is
// made: written in the script, or by one of the functions.
function count_one($one_value) {
    $one_table = array_count_values([$one_value]);
    return count($one_table);
}
function name_one($key_name) {
    $one_table = array_column([['id' => $key_name, 'size' => 1]], 'size', 'id');
    return count($one_table);
}
$one_names = ['a', 'k7', 'other', 7, 12, 1000];
for ($name_index = 0; $name_index < 24; $name_index++) {
    $one_name = $one_names[$name_index % 6];
    echo $name_index % 4 < 2 ? count_one($one_name) : name_one($one_name), ' ';
    $next_table = [$one_name => $name_index];
    echo $next_table[$one_name], ' ', isset($next_table['b']) ? 'b' : '-';
    $next_table['b'] = 'more';
    $next_table[$one_name] .= '+';
    unset($next_table['none']);
    echo ' ', $next_table[$one_name], ' ', count($next_table), ' ', $next_table['b'];
    unset($next_table[$one_name]);
    echo ' ', isset($next_table[$one_name]) ? 'there' : 'gone', "\n";
}

// What takes the hashes of a table nothing was looked for in: other tables
// written over it, joined with it, and rows of it taken out first.
for ($row_count = 3; $row_count <= 40; $row_count += 7) {
    $made_rows = make_rows($row_count, -1, -1, true);
    $first_table = array_column($made_rows, 'size', 'id');
    $joined_table = ['k1' => 'own', 'x' => 1, ...$first_table, 'k2' => 'after'];
    echo count($joined_table), ' ', $joined_table['k1'], ' ', $joined_table['k2'], ' ';
    $added_table = $first_table + ['k0' => 'no', 'k99' => 'yes'];
    echo count($added_table), ' ', $added_table['k0'], ' ', $added_table['k99'], ' ';
    $removed_table = array_column($made_rows, 'size', 'id');
    for ($key_number = 0; $key_number < $row_count; $key_number += 2) {
        unset($removed_table['k' . $key_number]);
    }
    $removed_table['k0'] = 'back';
    echo count($removed_table), ' ', $removed_table['k1'], ' ', $removed_table['k0'], ' ';
    $grown_table = array_count_values(array_column($made_rows, 'id'));
    for ($key_number = 0; $key_number < 60; $key_number++) {
        $grown_table['k' . $key_number] = ($grown_table['k' . $key_number] ?? 10) + $key_number;
    }
    echo count($grown_table), ' ', array_sum($grown_table), ' ', $grown_table['k1'], "\n";
}
