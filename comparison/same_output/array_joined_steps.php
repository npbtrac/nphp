<?php
// The steps the interpreter joins around the calls of epic 21 (a call and
// what is done with its result), with every kind of value they may meet:
// numbers that become floats, values that aren't there, and texts.

function show_value($value): void
{
    if ($value === null) {
        echo "null\n";
    } elseif ($value === (float) $value) {
        echo "float $value\n";
    } elseif ($value === (string) $value) {
        echo "text $value\n";
    } else {
        echo $value, "\n";
    }
}

function count_found(array $list, array $needles): string
{
    $found = 0;
    $missed = 0;
    $total = 0;
    foreach ($needles as $needle) {
        if (in_array($needle, $list, true)) {
            $found++;
        } else {
            $missed++;
        }
        if (array_key_exists($needle, $list)) {
            $total += 2;
        }
        $place = array_search($needle, $list);
        if ($place !== false) {
            $total += $place;
        }
    }
    return "$found $missed $total";
}

echo count_found([1, 2, 3, 'a', 'b'], [1, 'a', '1', 4, 9, 'zz']), "\n";
echo count_found(range(0, 9), [0, 9, 10, -1]), "\n";

// Numbers added twice, past the largest whole number and as floats.
foreach ([[1, 2], [PHP_INT_MAX, 1], [PHP_INT_MAX - 1, 1], [1.5, 2], [-3, -4], [PHP_INT_MIN, -1]] as [$start, $step]) {
    $sum = $start;
    for ($turn = 0; $turn < 3; $turn++) {
        $sum = $sum + $step + 1;
    }
    show_value($sum);
    $product = $start;
    for ($turn = 0; $turn < 3; $turn++) {
        $product = $product * 3 + 1;
    }
    show_value($product);
}

// A remainder compared, then counted.
$even = 0;
$odd = 0;
for ($turn = -5; $turn < 6; $turn++) {
    if ($turn % 2 === 0) {
        $even++;
    } else {
        $odd++;
    }
}
echo "$even $odd\n";
foreach ([7, 7.9, '7', true, null] as $number) {
    $count = 0;
    for ($turn = 0; $turn < 2; $turn++) {
        if ($number % 4 === 3) {
            $count++;
        }
    }
    show_value($count);
}
// Counters that stop being whole numbers.
$counter = PHP_INT_MAX - 1;
for ($turn = 0; $turn < 3; $turn++) {
    if ($turn < 5) {
        $counter++;
    }
}
show_value($counter);
foreach (['a9', null, 1.5, '7', 'Zz'] as $counter) {
    for ($turn = 0; $turn < 2; $turn++) {
        if (in_array($turn, [0, 1], true)) {
            $counter++;
        }
    }
    show_value($counter);
}

// Texts compared, the same and not, with the count after them.
$words = ['one', 'two', 'three', 'two', '1e1', '10'];
$same = 0;
$equal = 0;
foreach ($words as $index => $word) {
    $last = $words[count($words) - 1 - $index];
    if ($word === $last) {
        $same++;
    }
    if ($word == $last) {
        $equal++;
    }
    if ($word === $words[$index]) {
        $same++;
    }
}
echo "$same $equal\n";

// One byte of a text written in the script, also past its ends.
for ($turn = -4; $turn < 5; $turn++) {
    echo $turn, '=', 'abc'[$turn] ?? '-', ' ';
}
echo "\n";
for ($turn = 1; $turn < 4; $turn++) {
    $letter = 'abc'[$turn];
    show_value($letter);
}

// A text's number added to a sum.
$sum = 0;
foreach (['12', ' 7', '3.9', '1e2', '99999999999999999999', 'x'] as $text) {
    $sum += (int) $text;
}
show_value($sum);
$sum = 0.5;
foreach (['12', '7'] as $text) {
    $sum += (int) $text;
}
show_value($sum);
$sum = PHP_INT_MAX;
foreach (['1', '1'] as $text) {
    $sum += (int) $text;
}
show_value($sum);

// Keys looked at with a value for those that aren't there.
$table = ['a' => 1, 'b' => null, 5 => 'five', '' => 'empty'];
foreach (['a', 'b', 'c', 5, '5', 6, null, 5.0, true, ''] as $key) {
    $value = $table[$key] ?? 'none';
    echo array_key_exists($key, $table) ? 'has ' : 'lacks ', $value, "\n";
}
// Ranges only counted, summed or read, with numbers of each kind.
for ($turn = 1; $turn < 4; $turn++) {
    echo count(range(0, 10, $turn)), ' ', array_sum(range($turn, 1)), ' ';
    echo range(5, 5 + $turn)[$turn] ?? 'none', ' ', range(1, 2, 0.25)[$turn] ?? 'none', ' ';
    echo range('a', 'e')[$turn + 2] ?? 'none', ' ', max(range(-$turn, $turn)), "\n";
}
