<?php
// The array's own pointer past the end of an array, and the elements
// added after that. PHP keeps an array whose keys are its places apart
// from any other (a list; `[7 => 1]` is one, with seven places that hold
// nothing). A key a list has no room for makes another array of it, with
// no such places, and a pointer past the end keeps its number: it is
// farther than the new end, and only on an element once there are as many.
function show_key($label_text, $shown_key) {
    echo $label_text, ': ', $shown_key ?? 'none', "\n";
}

// One element, by its key: written in the array, and written to it.
for ($first_key = 0; $first_key <= 17; $first_key++) {
    $key_items = [$first_key => 1];
    next($key_items);
    $key_items[] = true;
    show_key("made with $first_key", key($key_items));
    $key_items = [];
    $key_items[$first_key] = 1;
    next($key_items);
    $key_items[] = true;
    show_key("written at $first_key", key($key_items));
}
$seven_items = [7 => 1];
next($seven_items);
$seven_items[] = true;
show_key('the array of the report', key($seven_items));

// Two and more elements, after `end` and `next`, and what comes later.
$list_items = [
    [1 => 1, 7 => 2], [0 => 1, 7 => 2], [6 => 1, 7 => 2], [3 => 1, 5 => 2, 7 => 3],
    [0, 1, 2, 3, 4, 5, 6, 7], [1 => 1, 2, 3, 4, 5, 6, 7], [0, 1, 2, 3, 4, 7 => 7],
    [0, 1, 2, 3, 7 => 7], [5 => 1, 6 => 2], [2 => 1, 15 => 2], [0, 15 => 1],
];
foreach ($list_items as $list_number => $grown_items) {
    end($grown_items);
    next($grown_items);
    echo $list_number, ':';
    for ($added_count = 0; $added_count < 20; $added_count++) {
        $grown_items[] = $added_count;
        echo ' ', key($grown_items) ?? 'none';
    }
    // The pointer is on an element again, and moves as any other.
    prev($grown_items);
    echo ' prev ', key($grown_items) ?? 'none';
    next($grown_items);
    next($grown_items);
    echo ' next ', key($grown_items) ?? 'none', "\n";
}

// The functions that move it while it is farther than the end.
$far_items = [7 => 'seven'];
next($far_items);
$far_items[] = 'eight';
echo next($far_items) === false ? 'false' : 'more', ' ', prev($far_items) === false ? 'false' : 'more', ' ';
echo current($far_items) === false ? 'false' : 'more', "\n";
for ($added_count = 0; $added_count < 8; $added_count++) {
    next($far_items);
    prev($far_items);
    $far_items[] = $added_count;
    echo key($far_items) ?? 'none', ' ';
}
echo "\n";
$far_items = [7 => 'seven'];
next($far_items);
$far_items[] = 'eight';
echo end($far_items), key($far_items), ' ', next($far_items) === false ? 'false' : 'more', ' ';
$far_items[] = 'nine';
echo current($far_items), ' ', reset($far_items), key($far_items), "\n";

// The pointer on an element goes with it.
$held_items = [3 => 'three', 5 => 'five', 7 => 'seven'];
next($held_items);
$held_items[] = 'eight';
echo current($held_items), key($held_items), next($held_items), next($held_items), "\n";

// Other keys a list has no room for, and one it has.
foreach (['name', -1, 2, 100, 8, 7] as $added_key) {
    foreach ([[7 => 1], [2 => 1], [1, 2], [4 => 1, 6 => 2]] as $list_number => $keyed_items) {
        end($keyed_items);
        next($keyed_items);
        $keyed_items[$added_key] = 'added';
        echo $added_key, ' in ', $list_number, ': ', key($keyed_items) ?? 'none';
        for ($added_count = 0; $added_count < 8; $added_count++) {
            $keyed_items[] = $added_count;
            echo ' ', key($keyed_items) ?? 'none';
        }
        echo "\n";
    }
}

// Elements of a list taken out before one is added.
for ($taken_count = 0; $taken_count < 8; $taken_count++) {
    foreach ([false, true] as $is_moved_first) {
        $taken_items = [0, 1, 2, 3, 4, 5, 6, 7];
        if ($is_moved_first) {
            end($taken_items);
            next($taken_items);
        }
        for ($taken_key = 0; $taken_key < $taken_count; $taken_key++) {
            unset($taken_items[$taken_key]);
        }
        if (!$is_moved_first) {
            end($taken_items);
            next($taken_items);
        }
        $taken_items[] = 'new';
        show_key("without the first $taken_count", key($taken_items));
    }
}
$taken_items = [6 => 1, 7 => 2];
end($taken_items);
next($taken_items);
unset($taken_items[7]);
$taken_items[] = 'new';
show_key('without the last', key($taken_items));
// The last one goes again: the pointer is at the end, no farther.
$taken_items = [7 => 1];
next($taken_items);
$taken_items[] = 'new';
unset($taken_items[8]);
$taken_items[] = 'newer';
show_key('the last taken out and another added', key($taken_items));

// A copy starts again at its first element, and the array it was made of
// when it is written while both hold it.
$first_items = [7 => 1];
next($first_items);
$second_items = $first_items;
$first_items[] = 2;
show_key('written', key($first_items));
show_key('not written', key($second_items));
$first_items = [7 => 1];
next($first_items);
$first_items[] = 2;
$second_items = $first_items;
$second_items[] = 3;
show_key('the array', key($first_items));
show_key('its copy', key($second_items));

// Moving the pointer, taking out a key that isn't there and adding nothing
// make the copy.
foreach ([[7 => 1], [2 => 1], ['name' => 1], [1, 2]] as $list_number => $shared_items) {
    foreach (['next', 'prev', 'unset', 'unset text', '+=', 'read'] as $done_first) {
        $first_items = $shared_items;
        end($first_items);
        next($first_items);
        $second_items = $first_items;
        if ($done_first === 'next') {
            next($first_items);
        } elseif ($done_first === 'prev') {
            prev($first_items);
        } elseif ($done_first === 'unset') {
            unset($first_items[5]);
        } elseif ($done_first === 'unset text') {
            unset($first_items['none']);
        } elseif ($done_first === '+=') {
            $first_items += $shared_items;
        } else {
            current($first_items);
        }
        echo $done_first, ' in ', $list_number, ': ', key($first_items) ?? 'none';
        $first_items[] = 2;
        echo ' ', key($first_items) ?? 'none', ' ', key($second_items) ?? 'none', "\n";
    }
}

// An array in an array, one found by its name, and one in a function.
$deep_items = ['inner' => [7 => 1]];
next($deep_items['inner']);
$deep_items['inner'][] = 2;
show_key('inside', key($deep_items['inner']));
$array_name = 'named_items';
$named_items = [7 => 1];
next($$array_name);
$$array_name[] = 2;
show_key('by its name', key($$array_name));
function add_past_end($given_items) {
    next($given_items);
    $given_items[] = 2;
    return key($given_items);
}
show_key('in a function', add_past_end([7 => 1]));
eval('$eval_items = [7 => 1]; next($eval_items); $eval_items[] = 2; show_key("in eval", key($eval_items));');
