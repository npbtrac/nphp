<?php
// The key `$list[] = ...` takes after elements were taken out with
// `unset` and written back by their keys. PHP keeps a list (an array
// whose keys are its places) apart from any other array: a list ends at
// its last element, and a value written past its end by a key makes the
// next key the one after it, also when the list had a later key before.
// Any other array keeps its largest key.
function show_keys($label_text, $shown_list) {
    $item_count = count($shown_list);
    $key_text = '';
    for ($probe_key = -3; $probe_key < 70; $probe_key++) {
        if (isset($shown_list[$probe_key])) {
            $key_text = $key_text . ' ' . $probe_key;
        }
    }
    $shown_list[] = 'mark';
    $next_key = 'none';
    for ($probe_key = -3; $probe_key < 140; $probe_key++) {
        if (isset($shown_list[$probe_key]) && $shown_list[$probe_key] === 'mark') {
            $next_key = $probe_key;
        }
    }
    echo $label_text, ': ', $item_count, ' [', $key_text, ' ] next ', $next_key, "\n";
}

// The last elements taken out, and one written back by its key.
$first_list = [1, 2, 3];
unset($first_list[2]);
unset($first_list[1]);
$first_list[1] = 5;
$first_list[] = 6;
echo isset($first_list[2]) ? 'two' : 'not two', ' ', isset($first_list[3]) ? 'three' : 'not three', "\n";
show_keys('written back', $first_list);
$second_list = [1, 2];
unset($second_list[0]);
unset($second_list[1]);
$second_list[0] = 5;
$second_list[] = 6;
echo isset($second_list[1]) ? 'one' : 'not one', ' ', isset($second_list[2]) ? 'two' : 'not two', "\n";
show_keys('all taken out', $second_list);

// With nothing written back by a key, the next key stays.
$kept_list = [1, 2];
unset($kept_list[1]);
$kept_list[] = 6;
show_keys('last taken out', $kept_list);
$kept_list = [1, 2];
unset($kept_list[0]);
unset($kept_list[1]);
$kept_list[] = 6;
show_keys('both taken out', $kept_list);
$kept_list = [1, 2, 3];
unset($kept_list[2], $kept_list[1], $kept_list[0]);
$kept_list['a'] = 5;
$kept_list[] = 6;
echo isset($kept_list['a']) ? 'a' : 'no a', ' ', isset($kept_list[3]) ? 'three' : 'not three', "\n";
show_keys('a name first', $kept_list);

// A key past the end, and one before it.
$far_list = [1, 2, 3, 4, 5];
unset($far_list[4], $far_list[3], $far_list[2]);
$far_list[3] = 7;
show_keys('past the end', $far_list);
$far_list[] = 8;
unset($far_list[4]);
unset($far_list[3]);
$far_list[0] = 9;
show_keys('an old key', $far_list);
$far_list[2] = 1;
show_keys('the next place', $far_list);

// Lists with an element taken out of the middle.
$holed_list = [1, 2, 3, 4, 5, 6];
unset($holed_list[2]);
unset($holed_list[5]);
show_keys('a hole', $holed_list);
unset($holed_list[4]);
unset($holed_list[3]);
show_keys('up to the hole', $holed_list);
$holed_list[2] = 7;
show_keys('the hole filled', $holed_list);
$holed_list = [1, 2, 3, 4, 5, 6];
unset($holed_list[1]);
unset($holed_list[5], $holed_list[4]);
$holed_list[1] = 8;
show_keys('written in a hole', $holed_list);
unset($holed_list[3]);
$holed_list[3] = 9;
show_keys('no list any more', $holed_list);

// A list that is half empty when its room is used up is no list after.
$thin_list = [1, 2, 3, 4, 5, 6, 7, 8];
unset($thin_list[1], $thin_list[2], $thin_list[3], $thin_list[4], $thin_list[5]);
$thin_list[] = 9;
unset($thin_list[8]);
unset($thin_list[7]);
$thin_list[7] = 1;
show_keys('half empty', $thin_list);
$full_list = [1, 2, 3, 4, 5, 6, 7, 8];
unset($full_list[1]);
$full_list[] = 9;
unset($full_list[8]);
unset($full_list[7]);
$full_list[7] = 1;
show_keys('nearly full', $full_list);

// Keys far past the end.
$near_list = [];
$near_list[7] = 1;
unset($near_list[7]);
$near_list[2] = 1;
show_keys('key seven', $near_list);
$near_list = [];
$near_list[8] = 1;
unset($near_list[8]);
$near_list[2] = 1;
show_keys('key eight', $near_list);
$near_list = [1, 2, 3, 4, 5];
$near_list[15] = 1;
unset($near_list[15]);
$near_list[6] = 1;
show_keys('key fifteen', $near_list);
$near_list = [1, 2, 3, 4, 5];
$near_list[16] = 1;
unset($near_list[16]);
$near_list[6] = 1;
show_keys('key sixteen', $near_list);
$near_list = [1, 2];
$near_list[-2] = 1;
unset($near_list[1]);
$near_list[1] = 1;
show_keys('below nothing', $near_list);

// Arrays with string keys keep their largest key.
$named_list = ['a' => 1, 5 => 2, 6 => 3];
unset($named_list[6]);
unset($named_list[5]);
$named_list[5] = 4;
show_keys('with a name', $named_list);
$named_list = [1, 2, 3];
$named_list['name'] = 4;
unset($named_list[2], $named_list[1]);
$named_list[1] = 5;
show_keys('a name added', $named_list);
$named_list = [1, 2, 3];
$named_list['1'] = 4;
unset($named_list[2], $named_list[1]);
$named_list['1'] = 5;
show_keys('a number in a string', $named_list);

// Arrays written with keys.
$keyed_list = [0 => 1, 1 => 2, 2 => 3];
unset($keyed_list[2], $keyed_list[1]);
$keyed_list[1] = 5;
show_keys('written keys', $keyed_list);
$keyed_list = [2 => 1, 3 => 2];
show_keys('from two', $keyed_list);
unset($keyed_list[3]);
show_keys('from two, shorter', $keyed_list);
unset($keyed_list[2]);
$keyed_list[1] = 5;
show_keys('from two, emptied', $keyed_list);
$keyed_list = [5 => 'x', 'y', 'z'];
unset($keyed_list[7], $keyed_list[6]);
$keyed_list[6] = 'w';
show_keys('from five', $keyed_list);
$keyed_list = [9 => 'x', 'y'];
unset($keyed_list[10], $keyed_list[9]);
$keyed_list[3] = 'w';
show_keys('from nine', $keyed_list);
$keyed_list = [1 => 'x', 0 => 'y', 2 => 'z'];
unset($keyed_list[2], $keyed_list[1]);
$keyed_list[1] = 'w';
show_keys('out of order', $keyed_list);
$turn_number = 3;
$keyed_list = [$turn_number => 'x', $turn_number + 1 => 'y'];
unset($keyed_list[4]);
unset($keyed_list[3]);
$keyed_list[2] = 'w';
show_keys('keys worked out', $keyed_list);
$keyed_list = [$turn_number, 1 => $turn_number + 1, 2 => 5];
unset($keyed_list[2], $keyed_list[1]);
$keyed_list[1] = 'w';
show_keys('values worked out', $keyed_list);

// Copies: each goes on from what the array was when it was copied.
$source_list = [1, 2, 3, 4];
unset($source_list[3]);
unset($source_list[2]);
$copied_list = $source_list;
$copied_list[2] = 7;
$source_list[] = 8;
show_keys('the copy', $copied_list);
show_keys('the source', $source_list);
$source_list = [1, 2, 3, 4];
$copied_list = $source_list;
unset($copied_list[3], $copied_list[2], $copied_list[1]);
$copied_list[1] = 7;
show_keys('a changed copy', $copied_list);
show_keys('its source', $source_list);
function shorten_list($given_list) {
    unset($given_list[count($given_list) - 1]);
    unset($given_list[count($given_list) - 1]);
    $given_list[count($given_list)] = 'back';
    return $given_list;
}
$source_list = [1, 2, 3, 4, 5];
show_keys('from a function', shorten_list($source_list));
show_keys('given to it', $source_list);
show_keys('twice', shorten_list(shorten_list($source_list)));

// The copy of an array with no element is a new array with its next key.
$source_list = ['a' => 1, 4 => 2];
unset($source_list['a'], $source_list[4]);
$copied_list = $source_list;
$copied_list[6] = 1;
unset($copied_list[6]);
$copied_list[2] = 1;
$source_list[6] = 1;
unset($source_list[6]);
$source_list[2] = 1;
show_keys('an emptied copy', $copied_list);
show_keys('emptied itself', $source_list);

// Arrays added: the left one's copy, with what the right one has more.
$left_list = [1, 2, 3];
unset($left_list[2], $left_list[1]);
$right_list = [4, 5];
$sum_list = $left_list + $right_list;
show_keys('a sum', $sum_list);
$left_list += $right_list;
show_keys('added to', $left_list);
$left_list = [1, 2];
unset($left_list[1], $left_list[0]);
$sum_list = $left_list + [5 => 1, 2 => 3];
show_keys('added to none', $sum_list);
$sum_list = $left_list + ['a' => 1];
$sum_list[] = 2;
show_keys('a name added to none', $sum_list);
$sum_list = [] + [1, 2, 3];
unset($sum_list[2], $sum_list[1]);
$sum_list[1] = 4;
show_keys('none and a list', $sum_list);

// A list emptied with `= []` is a new one.
$long_list = [];
for ($turn_index = 0; $turn_index < 40; $turn_index++) {
    $long_list[] = $turn_index;
}
for ($turn_index = 0; $turn_index < 30; $turn_index++) {
    unset($long_list[count($long_list) - 1]);
}
$long_list[12] = 1;
show_keys('made shorter', $long_list);
$long_list[40] = 1;
unset($long_list[40]);
$long_list[14] = 1;
show_keys('still a list', $long_list);
$long_list = [];
$long_list[9] = 1;
unset($long_list[9]);
$long_list[1] = 1;
show_keys('new again', $long_list);
$long_list = [];
$long_list[3] = 1;
for ($turn_index = 0; $turn_index < 8; $turn_index++) {
    $long_list[] = $turn_index;
}
unset($long_list[11], $long_list[10]);
$long_list[10] = 1;
show_keys('grown with a hole', $long_list);

// The same array made in each turn of a loop.
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $turn_list = [$turn_index, $turn_index + 1, 5, 6];
    unset($turn_list[3]);
    unset($turn_list[2]);
    $turn_list[$turn_index] = 7;
    $turn_list[] = 8;
    show_keys('turn ' . $turn_index, $turn_list);
}

// An array in an array.
$outer_list = ['inner' => [1, 2, 3], 'other' => [1, 2, 3]];
unset($outer_list['inner'][2]);
unset($outer_list['inner'][1]);
$outer_list['inner'][1] = 4;
$outer_list['inner'][] = 5;
$outer_list['other'][] = 5;
show_keys('inner', $outer_list['inner']);
show_keys('other', $outer_list['other']);

// `unset` of a key that isn't there makes the array the variable's own,
// and so does `+=` that adds nothing: a new array, when it has no
// element.
$old_list = ['a' => 1, 4 => 2];
unset($old_list['a'], $old_list[4]);
$other_list = $old_list;
unset($other_list[1]);
$old_list[0] = 6;
$other_list[0] = 3;
show_keys('unset of nothing', $other_list);
show_keys('what it was copied from', $old_list);
$old_list = ['a' => 1, 4 => 2];
unset($old_list['a'], $old_list[4]);
$other_list = $old_list;
$other_list += [];
$other_list[1] = 7;
show_keys('nothing added', $other_list);
$outer_list = ['inner' => ['a' => 1, 4 => 2]];
unset($outer_list['inner']['a'], $outer_list['inner'][4]);
$other_list = $outer_list['inner'];
unset($outer_list['inner'][3]);
$outer_list['inner'][0] = 3;
$other_list[0] = 3;
show_keys('unset of nothing, inside', $outer_list['inner']);
show_keys('its copy', $other_list);

// `+=` adds to the array the variable holds when nothing else holds it.
$old_list = ['a' => 1, 4 => 2];
unset($old_list['a'], $old_list[4]);
$old_list += [1 => 7];
show_keys('added to an emptied one', $old_list);
$outer_list = ['inner' => ['a' => 1, 4 => 2]];
unset($outer_list['inner']['a'], $outer_list['inner'][4]);
$outer_list['inner'] += [1 => 7];
show_keys('added to one inside', $outer_list['inner']);
$old_list = ['a' => 1, 4 => 2];
unset($old_list['a'], $old_list[4]);
$sum_list = $old_list + [1 => 7];
show_keys('a sum with an emptied one', $sum_list);

// A list emptied with `= []` and filled again is a new one, also where
// it has an element taken out.
$long_list = [7, 6, 3, 8, 2, 3, 4, 6, 1, 7, 3, 3, 4, 6, 1, 4];
$long_list['1'] = 7;
$long_list = [];
for ($turn_index = 0; $turn_index < 7; $turn_index++) {
    $long_list[] = $turn_index;
}
unset($long_list[1]);
show_keys('filled again', $long_list);
unset($long_list[2], $long_list[3], $long_list[4]);
$long_list[] = 7;
$long_list[] = 8;
unset($long_list[8]);
unset($long_list[7]);
$long_list[7] = 9;
show_keys('half empty again', $long_list);

// An array written in the script and given to a variable is a new array:
// nothing stays of the long list the variable held before, whose last
// elements were taken out, also in a loop and in a function.
function make_long_list() {
    $long_list = [];
    for ($item_index = 0; $item_index < 20; $item_index++) {
        $long_list[] = $item_index;
    }
    for ($item_index = 19; $item_index >= 3; $item_index--) {
        unset($long_list[$item_index]);
    }
    return $long_list;
}
function fill_list($turn_count, $far_key) {
    $own_list = [1, 2];
    $own_list[$far_key] = $turn_count;
    unset($own_list[$far_key]);
    $own_list[3] = 1;
    return $own_list;
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $kept_list = make_long_list();
    $kept_list = [1, 2];
    $kept_list[9] = 1;
    unset($kept_list[9]);
    $kept_list[3] = 1;
    show_keys('written again, turn ' . $turn_index, $kept_list);
    $kept_list = make_long_list();
    $kept_list = [1, 2];
    $kept_list[] = 3;
    $kept_list[10] = 4;
    unset($kept_list[10]);
    $kept_list[5] = 4;
    show_keys('written and added to, turn ' . $turn_index, $kept_list);
    $kept_list = make_long_list();
    $kept_list = [$turn_index];
    $kept_list[12] = 1;
    unset($kept_list[12]);
    $kept_list[2] = 1;
    show_keys('one value, turn ' . $turn_index, $kept_list);
    $kept_list = make_long_list();
    $kept_list = [5 => 1, 2];
    $kept_list[] = 3;
    unset($kept_list[7], $kept_list[6]);
    $kept_list[6] = 4;
    show_keys('written with a key, turn ' . $turn_index, $kept_list);
    $kept_list = make_long_list();
    $kept_list = [];
    $kept_list[] = 1;
    $kept_list[8] = 1;
    unset($kept_list[8]);
    $kept_list[2] = 1;
    show_keys('emptied, turn ' . $turn_index, $kept_list);
    show_keys('in a function, turn ' . $turn_index, fill_list($turn_index, 9 + $turn_index));
}
