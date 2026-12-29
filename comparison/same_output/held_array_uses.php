<?php
// An array that a value of the same statement holds too, and that is
// written after it: PHP lets go of such a value where it was used, so the
// variable's array is changed where it is. Seen in an array with no
// element: a copy of it is a new array, which forgets how it was made, so
// that a small key written there makes the next key the one after it.
function yes() {
    return true;
}
function give_same($given_items) {
    return $given_items;
}
function give_counted($given_items) {
    $turn_total = 0;
    for ($turn_index = 0; $turn_index < 3; $turn_index++) {
        $turn_total += $turn_index;
        if ($turn_total > 100) {
            return 1;
        }
    }
    return $given_items;
}
function pick_value($given_items, $is_given) {
    return $is_given ? $given_items : 1;
}
function give_early($given_items, $is_given) {
    if ($is_given) {
        return $given_items;
    }
    return 2;
}
function give_typed(array $given_items): array {
    return $given_items;
}
function give_from_list($given_items) {
    $made_list = [$given_items];
    return $made_list[0];
}
function write_own($given_items, $other_items) {
    $given_items[] = 2;
    return 3;
}
// Writes the key 0 and the next one, and empties the array again.
function show_keys($label_text, &$shown_items) {
    $shown_items[0] = 5;
    $shown_items[] = 1;
    echo $label_text, ':';
    foreach ($shown_items as $item_key => $item_value) {
        echo ' ', $item_key;
    }
    echo "\n";
}

// The comparison this was found with.
$made_items = [];
$made_items[100] = 1;
unset($made_items[100]);
if ($made_items !== (array) $made_items) {
    echo "not the same\n";
}
$made_items[0] = 5;
$made_items[] = 1;
foreach ($made_items as $item_key => $item_value) {
    echo $item_key, ' ';
}
echo "\n";

// Several elements taken out, one of them by a key below 0.
$made_items = [];
$made_items[-5] = 1;
$made_items[40] = 2;
$made_items['name'] = 3;
unset($made_items[40], $made_items[-5], $made_items['name']);
$is_same = $made_items === (array) $made_items;
$made_items[0] = 5;
$made_items[] = 1;
foreach ($made_items as $item_key => $item_value) {
    echo $item_key, ' ';
}
echo $is_same ? 'same' : 'another', "\n";
$made_items = [];
$made_items[-5] = 1;
unset($made_items[-5]);
if ((array) $made_items == [1]) {
    echo "one\n";
}
$made_items[-9] = 5;
$made_items[] = 1;
foreach ($made_items as $item_key => $item_value) {
    echo $item_key, ' ';
}
echo "\n";
$made_items = [];
$made_items[-5] = 1;
$made_items[20] = 1;
unset($made_items[20], $made_items[-5]);
if (give_same($made_items)) {
    echo "some\n";
}
$made_items[] = 5;
$made_items[3] = 1;
$made_items[] = 1;
foreach ($made_items as $item_key => $item_value) {
    echo $item_key, ' ';
}
echo "\n";

// A copy that is there while the array is written is one, and the array
// a new one; a copy that went before is none.
$made_items = [];
$made_items[100] = 1;
unset($made_items[100]);
$kept_items = $made_items;
$made_items[0] = 5;
$made_items[] = 1;
$kept_items[1] = 5;
$kept_items[] = 1;
foreach ($made_items as $item_key => $item_value) {
    echo $item_key, ' ';
}
foreach ($kept_items as $item_key => $item_value) {
    echo $item_key, ' ';
}
$made_items = [];
$made_items[100] = 1;
unset($made_items[100]);
$kept_items = $made_items;
unset($kept_items);
$made_items[0] = 5;
$made_items[] = 1;
foreach ($made_items as $item_key => $item_value) {
    echo $item_key, ' ';
}
echo "\n";

// Each kind of value that holds one, in a scope that writes it on each
// turn of a loop.
function write_after_uses($turn_count) {
    $is_known = yes();
    $other_number = 5;
    $call_name = 'give_same';
    for ($use_index = 0; $use_index < $turn_count; $use_index++) {
        $made_items = [];
        $made_items[100] = 1;
        unset($made_items[100]);
        switch ($use_index) {
            case 0:
                (array) $made_items;
                break;
            case 1:
                if ((array) $made_items) {
                    echo 'some ';
                }
                break;
            case 2:
                $is_same = empty((array) $made_items) && (array) $made_items == [];
                break;
            case 3:
                $is_same = ((array) $made_items ? 1 : 2) + (!(array) $made_items ? 1 : 2);
                break;
            case 4:
                while (($is_known ? $made_items : $other_number) == 1) {
                    echo 'one ';
                }
                break;
            case 5:
                do {
                    $is_same = ($made_items ?? 1) == 2;
                } while (($no_items ?? $made_items) == 1);
                break;
            case 6:
                give_same($made_items);
                give_counted($made_items);
                break;
            case 7:
                $is_same = give_same($made_items) == 1 || give_counted($made_items) == 1;
                break;
            case 8:
                if (pick_value($made_items, true) == 1 || give_early($made_items, true)) {
                    echo 'one ';
                }
                break;
            case 9:
                $is_same = give_typed($made_items) == 1 || give_from_list($made_items) == 1;
                break;
            case 10:
                $is_same = [$made_items] == 1 || [[$made_items, 3], 'a' => $made_items] == 2;
                break;
            case 11:
                [$made_items];
                $is_same = [$made_items, 3][1] + write_own((array) $made_items, [$made_items]);
                break;
            case 12:
                $is_same = match (true) {
                    default => $made_items,
                } == 1;
                break;
            case 13:
                switch (give_same($made_items)) {
                    case 1:
                        echo 'one ';
                        break;
                    default:
                        break;
                }
                switch (true) {
                    case (array) $made_items == 3:
                    case give_counted($made_items) == 2:
                        echo 'number ';
                }
                break;
            case 14:
                $is_same = isset(((array) $made_items)[3]) || ((array) $made_items)[3] ?? false;
                break;
            case 15:
                $is_same = ($kept_items = $made_items) == 1;
                $kept_items = 1;
                break;
            case 16:
                for ($step_index = 0, (array) $made_items == 1; $step_index < 2; $step_index++, give_same($made_items)) {
                    $is_same = @(array) $made_items == 1;
                }
                break;
            case 17:
                $is_same = $call_name($made_items) == 1;
                $call_name($made_items);
                break;
            case 18:
                $is_same = (fn() => $made_items)() == 1;
                break;
            case 19:
                $is_same = (array) $made_items + [] == 1 || ((array) $made_items <=> 3) == 0;
                break;
            case 20:
                foreach ((array) $made_items as $item_value) {
                    echo $item_value;
                }
                $is_same = [...[$made_items]] == 1;
                break;
            case 21:
                [$kept_items] = [give_same($made_items)];
                $kept_items = 1;
                break;
            case 22:
                $is_same = min($made_items, 5) == 1 || max(1, 2, $made_items) == 1;
                $is_same = max($made_items, $made_items) == 1;
                break;
            case 23:
                $is_same = $call_name($call_name($made_items)) == 1;
                $is_same = give_same(given_items: $made_items) == 1;
                break;
            case 24:
                $is_same = array_values($made_items) == 1;
                $is_same = is_callable($made_items) || count((array) $made_items) == 1;
                break;
            case 25:
                $is_same = call_user_func($call_name, $made_items) == 1;
                $is_same = call_user_func_array($call_name, [$made_items]) == 1;
                break;
        }
        $made_items[0] = 5;
        $made_items[] = 1;
        echo $use_index, ':';
        foreach ($made_items as $item_key => $item_value) {
            echo ' ', $item_key;
        }
        echo "\n";
    }
}
write_after_uses(26);

// The same in the code of an eval, and of one that gives it.
$made_items = [];
$made_items[100] = 1;
unset($made_items[100]);
$is_same = eval('return $made_items;') == 1;
eval('return $made_items;');
$made_items[0] = 5;
$made_items[] = 1;
foreach ($made_items as $item_key => $item_value) {
    echo $item_key, ' ';
}
eval('$made_items = []; $made_items[100] = 1; unset($made_items[100]);
if ($made_items !== (array) $made_items) { echo "not the same"; }
$is_same = (array) $made_items == 1;
$made_items[0] = 5; $made_items[] = 1;
foreach ($made_items as $item_key => $item_value) { echo $item_key, " "; }');
echo "\n";

// A variable used with `&`, and one found by its name.
$linked_items = [];
$linked_items[100] = 1;
unset($linked_items[100]);
if ($linked_items !== (array) $linked_items) {
    echo "not the same\n";
}
show_keys('by reference', $linked_items);
$linked_items = [];
$linked_items[100] = 1;
unset($linked_items[100]);
$other_link = &$linked_items;
$is_same = (array) $linked_items == give_same($other_link);
show_keys('two names', $other_link);
$found_items = [];
$found_items[100] = 1;
unset($found_items[100]);
$found_name = 'found_items';
$is_same = $$found_name == 1;
if ($$found_name) {
    echo "some\n";
}
$found_items[0] = 5;
$found_items[] = 1;
foreach ($found_items as $item_key => $item_value) {
    echo $item_key, ' ';
}
echo "\n";

// The array's own pointer, past its end, stays there when an element is
// added, where that of a copy starts again.
$walked_items = [1, 2];
next($walked_items);
next($walked_items);
if ((array) $walked_items === [1]) {
    echo "one\n";
}
$walked_items[] = 3;
echo current($walked_items), "\n";
$walked_items = [1, 2];
next($walked_items);
next($walked_items);
$is_same = ($is_same ? $walked_items : $walked_items) == [1];
$walked_items[] = 3;
echo current($walked_items), "\n";

// A `static` variable's array, given by a function and written by it.
function keep_items($is_written) {
    static $kept_static = [];
    if ($is_written) {
        $kept_static[0] = 5;
        $kept_static[] = 1;
        foreach ($kept_static as $item_key => $item_value) {
            echo $item_key, ' ';
        }
        return 1;
    }
    $kept_static[100] = 1;
    unset($kept_static[100]);
    return $kept_static;
}
function give_static() {
    static $kept_number = 0;
    static $kept_static = [1];
    $kept_number++;
    return $kept_number > 3 ? $kept_static : $kept_number;
}
$is_same = keep_items(false) == 1;
keep_items(true);
$other_items = [];
for ($turn_index = 0; $turn_index < 5; $turn_index++) {
    $other_items[] = give_static() == 1;
    if (give_static()) {
        $other_items[] = $turn_index;
    }
}
echo count($other_items), ' ', give_static()[0], "\n";
