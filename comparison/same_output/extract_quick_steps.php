<?php
// `extract` of an array read where its variable is, and
// `count(get_defined_vars())`, each in one step: the same call many
// times, on arrays with the same keys and with others, so that what the
// place found for one array is used, or not, for the next.
function show_four($first_value, $second_value, $third_value, $fourth_value)
{
    echo $first_value === null ? 'null' : $first_value, ' ';
    echo $second_value === null ? 'null' : $second_value, ' ';
    echo $third_value === null ? 'null' : $third_value, ' ';
    echo $fourth_value === null ? 'null' : $fourth_value, "\n";
}

function take_plain($given_items)
{
    $first_number = 5;
    $taken_count = extract($given_items);
    show_four($first_number, $second_number ?? null, $taken_count, count(get_defined_vars()));
}

function take_flagged($given_items, $flag_number)
{
    $first_number = 5;
    $taken_count = -1;
    if ($flag_number === 0) {
        $taken_count = extract($given_items, EXTR_OVERWRITE);
    } elseif ($flag_number === 1) {
        $taken_count = extract($given_items, EXTR_SKIP);
    } elseif ($flag_number === 2) {
        $taken_count = extract($given_items, EXTR_PREFIX_SAME, 'old');
    } elseif ($flag_number === 3) {
        $taken_count = extract($given_items, EXTR_PREFIX_ALL, 'new');
    } elseif ($flag_number === 4) {
        $taken_count = extract($given_items, EXTR_PREFIX_INVALID, 'new');
    } elseif ($flag_number === 5) {
        $taken_count = extract($given_items, EXTR_PREFIX_IF_EXISTS, 'new');
    } else {
        $taken_count = extract($given_items, EXTR_IF_EXISTS);
    }
    show_four($first_number, $second_number ?? null, $new_first_number ?? null, $new_second_number ?? null);
    show_four($old_first_number ?? null, $new_0 ?? null, $taken_count, count(get_defined_vars()));
}

function take_twice($given_items)
{
    $first_number = 5;
    $taken_count = extract($given_items, EXTR_SKIP);
    $taken_count += extract(
        $given_items,
        EXTR_PREFIX_ALL,
        'new'
    );
    return $first_number + $second_number + $new_first_number + $new_second_number + $taken_count + count(get_defined_vars());
}

function take_empty_prefix($given_items)
{
    $taken_count = extract($given_items, EXTR_PREFIX_ALL, '');
    show_four($_first_number ?? null, $_second_number ?? null, $first_number ?? null, $taken_count);
}

function take_own($given_items)
{
    $taken_count = extract($given_items);
    show_four($given_items, $first_number ?? null, $taken_count, count(get_defined_vars()));
}

function take_texts($given_items)
{
    $first_text = 'kept';
    $taken_count = extract($given_items);
    $first_text .= '!';
    $second_list[] = 9;
    show_four($first_text, count($second_list), $given_items['first_text'], count($given_items['second_list']));
    show_four($third_value ?? 'none', $fourth_float ?? null, $taken_count, count(get_defined_vars()));
}

function take_many($given_items)
{
    $taken_count = extract($given_items);
    show_four($name_1 ?? null, $name_9 ?? null, $name_17 ?? null, $taken_count);
    return count(get_defined_vars());
}

function take_deeper($given_items, $depth_left)
{
    $taken_count = extract($given_items, EXTR_SKIP);
    if ($depth_left > 0) {
        return take_deeper(['depth_left' => 100, 'first_number' => $depth_left], $depth_left - 1) + $first_number;
    }
    return $first_number + $taken_count + count(get_defined_vars());
}

function count_made($made_name, $made_count)
{
    $first_count = count(get_defined_vars());
    for ($made_index = 0; $made_index < $made_count; $made_index++) {
        ${$made_name . $made_index} = $made_index;
    }
    $second_count = count(get_defined_vars());
    unset($first_count);
    return $second_count * 100 + count(get_defined_vars());
}

for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    take_plain(['first_number' => $turn_index, 'second_number' => $turn_index * 2]);
}
// Other keys, the same keys in another order, and keys that name no
// variable of the function's code.
take_plain(['second_number' => 7, 'first_number' => 8]);
take_plain(['second_number' => 9]);
take_plain(['first_number' => 10, 'second_number' => 11, 'third_number' => 12]);
take_plain(['first_number' => 13, 'second_number' => 14]);
take_plain([]);
take_plain([3 => 15, 'second_number' => 16]);
take_plain(['' => 17, 'second_number' => 18]);
take_plain(['GLOBALS' => 21, 'second_number' => 22]);
take_plain(['two words' => 23, 'second_number' => 24]);
take_plain(['taken_count' => 25, 'second_number' => 26]);
take_plain([27, 28]);

// A key made as the script runs, the same string each turn and another.
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $made_key = ($turn_index === 2 ? 'first' : 'second') . '_number';
    take_plain([$made_key => $turn_index + 30]);
    $made_items = [];
    $made_items['first_' . 'number'] = $turn_index + 40;
    $made_items['second_number'] = $turn_index + 50;
    take_plain($made_items);
}

// An array with an element taken out, then with every element.
$holed_items = ['first_number' => 60, 'third_number' => 61, 'second_number' => 62];
take_plain($holed_items);
unset($holed_items['third_number']);
take_plain($holed_items);
take_plain($holed_items);
unset($holed_items['first_number']);
take_plain($holed_items);

for ($flag_number = 0; $flag_number < 7; $flag_number++) {
    for ($turn_index = 0; $turn_index < 3; $turn_index++) {
        take_flagged(['first_number' => $turn_index + 70, 'second_number' => $flag_number], $flag_number);
    }
    take_flagged([4, 'first_number' => 80], $flag_number);
}

$twice_total = 0;
for ($turn_index = 0; $turn_index < 5; $turn_index++) {
    $twice_total += take_twice(['first_number' => $turn_index, 'second_number' => $turn_index * 3]);
}
echo $twice_total, "\n";

for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    take_empty_prefix(['first_number' => $turn_index, 'second_number' => $turn_index + 1]);
    take_own(['given_items' => $turn_index + 90, 'first_number' => $turn_index]);
    take_own(['first_number' => $turn_index + 95]);
    take_texts([
        'first_text' => 'text' . $turn_index,
        'second_list' => [$turn_index, $turn_index],
        'third_value' => $turn_index === 1 ? null : true,
        'fourth_float' => $turn_index / 4,
    ]);
}

$many_items = [];
for ($name_index = 0; $name_index < 20; $name_index++) {
    $many_items['name_' . $name_index] = $name_index * 2;
}
echo take_many($many_items), ' ', take_many($many_items), "\n";
echo take_many(['name_1' => 1, 'name_2' => 2, 'name_3' => 3, 'name_4' => 4, 'name_5' => 5,
    'name_6' => 6, 'name_7' => 7, 'name_8' => 8, 'name_9' => 9]), "\n";
echo take_many(['name_1' => 1, 'name_2' => 2, 'name_3' => 3, 'name_4' => 4, 'name_5' => 5,
    'name_6' => 6, 'name_7' => 7, 'name_8' => 8, 'name_9' => 9]), "\n";

echo take_deeper(['first_number' => 1], 3), ' ', take_deeper(['first_number' => 2], 0), "\n";
echo count_made('made_', 0), ' ', count_made('made_', 3), ' ', count_made('made_', 12), "\n";

// In the script's own scope, in a loop of numbers.
$scope_total = 0;
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    $scope_items = ['scope_first' => $turn_index, 'scope_second' => $turn_index * 5];
    $scope_count = extract($scope_items);
    $scope_total += $scope_first + $scope_second + $scope_count;
    $scope_count = extract($scope_items, EXTR_PREFIX_ALL, 'top');
    $scope_total += $top_scope_first + $top_scope_second + $scope_count;
}
echo $scope_total, "\n";

// No array: PHP's warning, then its error.
function take_missing()
{
    $first_number = 5;
    for ($turn_index = 0; $turn_index < 2; $turn_index++) {
        $taken_count = extract($missing_items);
        echo $taken_count, "\n";
    }
}
take_missing();
