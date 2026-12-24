<?php
// A function that gives back a changed copy of the array it was given:
// the caller's array stays as it was, and so does every array that shares
// what an earlier call gave back, though that copy is written over the
// one the variable holds when nothing else uses it.
function change_copy($given_list, $place_key, $new_value) {
    $given_list[$place_key] = $new_value;
    return $given_list;
}
function change_first($given_list, $new_value) {
    $given_list[0] = $new_value;
    return $given_list;
}
function change_named($given_list, $new_value) {
    $given_list['name'] = $new_value;
    return $given_list;
}
function add_last($given_list, $new_value) {
    $given_list[] = $new_value;
    return $given_list;
}
function change_twice($given_list, $place_key, $new_value) {
    $given_list[$place_key] = $new_value;
    $given_list[$place_key + 1] = $new_value + 1;
    return $given_list;
}
function give_other($given_list, $place_key, $new_value) {
    $other_list = $given_list;
    $other_list[$place_key] = $new_value;
    return $given_list;
}
function show_list($label_text, $shown_list) {
    echo $label_text, ':';
    for ($show_index = 0; $show_index < count($shown_list); $show_index++) {
        if (isset($shown_list[$show_index])) {
            $shown_item = $shown_list[$show_index];
            echo ' ', $shown_item === null ? 'null' : $shown_item;
        } else {
            echo ' -';
        }
    }
    echo "\n";
}

$kept_list = [1, 2, 3, 4, 5, 6, 7, 8];
$total_number = 0;
for ($turn_index = 0; $turn_index < 40; $turn_index++) {
    $changed_list = change_copy($kept_list, $turn_index % 8, $turn_index * 10);
    $total_number += $changed_list[$turn_index % 8] + $kept_list[$turn_index % 8] + count($changed_list);
    $total_number += $changed_list == $kept_list ? 1 : 0;
}
echo $total_number, "\n";
show_list('kept', $kept_list);
show_list('changed', $changed_list);

// What shares the copy of an earlier turn keeps it.
$seen_items = [];
$last_list = [0, 0, 0];
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    $changed_list = change_copy($last_list, $turn_index % 3, $turn_index + 1);
    if ($turn_index % 2 == 0) {
        $seen_items[] = $changed_list;
    }
    $shared_list = $changed_list;
    $changed_list = change_copy($last_list, 0, 100 + $turn_index);
    show_list("shared $turn_index", $shared_list);
    show_list("changed $turn_index", $changed_list);
}
for ($seen_index = 0; $seen_index < count($seen_items); $seen_index++) {
    show_list("seen $seen_index", $seen_items[$seen_index]);
}
show_list('last', $last_list);

// The array given changes between the turns: longer, shorter, with a
// place taken out, with strings and arrays in it, with keys that are
// strings.
$grown_list = [1];
for ($turn_index = 0; $turn_index < 8; $turn_index++) {
    $changed_list = change_copy($grown_list, 0, $turn_index);
    show_list("grown $turn_index", $changed_list);
    $grown_list[] = $turn_index;
    if ($turn_index == 5) {
        $grown_list = ['a', 'b'];
    }
    if ($turn_index == 6) {
        unset($grown_list[0]);
    }
}
$text_list = ['one', 'two', 'three'];
for ($turn_index = 0; $turn_index < 9; $turn_index++) {
    $changed_list = change_copy($text_list, $turn_index % 3, 'turn ' . $turn_index);
    $text_list[($turn_index + 1) % 3] = 'kept ' . $turn_index;
    show_list("text $turn_index", $changed_list);
}
show_list('text kept', $text_list);
$named_list = ['name' => 'first', 'size' => 3];
$name_total = '';
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    $changed_list = change_named($named_list, 'name ' . $turn_index);
    $name_total .= $changed_list['name'] . ',' . $named_list['name'] . ',' . $changed_list['size'] . ';';
    $changed_list = change_copy($named_list, 'size', $turn_index);
    $name_total .= $changed_list['name'] . ',' . $changed_list['size'] . ';';
    $changed_list = change_copy($named_list, 'new ' . ($turn_index % 2), $turn_index);
    $name_total .= count($changed_list) . ',' . count($named_list) . ';';
}
echo $name_total, "\n";
$inner_list = [[1, 2], [3, 4], 'text'];
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    $changed_list = change_copy($inner_list, $turn_index % 3, [$turn_index, $turn_index + 1]);
    $picked_list = $changed_list[$turn_index % 3];
    echo count($changed_list), ' ', $picked_list[0], ' ', $picked_list[1], ' ', count($inner_list[0]), ' ', $inner_list[2], "\n";
}

// The value stored and the key: fixed ones, the array itself, the
// variable the copy goes to, a variable with no value, keys of other
// types.
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $changed_list = change_first($kept_list, $turn_index);
    $changed_list = change_copy($changed_list, 1, $turn_index);
    $changed_list = change_copy($changed_list, 2, $changed_list[0] + $changed_list[1]);
    show_list("own $turn_index", $changed_list);
    $changed_list = change_copy($kept_list, 3, 'fixed');
    $changed_list = change_copy($kept_list, $turn_index, $kept_list);
    echo count($changed_list), ' ', count($changed_list[$turn_index]), ' ', count($kept_list), "\n";
    $changed_list = change_copy($kept_list, $changed_list[7], $turn_index);
    echo count($changed_list), "\n";
    $changed_list = change_copy($kept_list, '2', 2.5);
    $changed_list = change_copy($changed_list, true, null);
    show_list("typed $turn_index", $changed_list);
    $changed_list = change_copy($kept_list, 1, $missing_value);
    show_list("missing $turn_index", $changed_list);
    $changed_list = add_last($kept_list, $turn_index);
    $changed_list = add_last($changed_list, $turn_index);
    echo count($changed_list), ' ', count($kept_list), "\n";
    $changed_list = change_twice($kept_list, $turn_index, $turn_index * 3);
    show_list("twice $turn_index", $changed_list);
    $changed_list = give_other($kept_list, $turn_index, 9);
    show_list("other $turn_index", $changed_list);
}

// A copy that is not of an array, and one that makes an array.
$text_value = 'abc';
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $changed_text = change_copy($text_value, $turn_index, 'x');
    echo $changed_text, ' ', $text_value, "\n";
    $made_list = change_copy(null, $turn_index, $turn_index);
    echo count($made_list), ' ', $made_list[$turn_index], "\n";
    $changed_list = change_copy($changed_text, 0, 'y');
    echo $changed_list, "\n";
}
show_list('kept at the end', $kept_list);
