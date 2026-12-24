<?php
// The array's own pointer where an array is written again where it is.
function show_pointer($shown_list) {
    return (key($shown_list) ?? 'none') . ':' . (current($shown_list) === false ? 'F' : current($shown_list));
}
function change_item($given_list, $item_key, $new_value) {
    $given_list[$item_key] = $new_value;
    return $given_list;
}
function add_item($given_list, $new_value) {
    $given_list[] = $new_value;
    return $given_list;
}
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    // A list written in the script over one whose pointer moved.
    $plain_list = [1, 2, 3];
    echo show_pointer($plain_list), ' ';
    next($plain_list);
    next($plain_list);
    echo show_pointer($plain_list), ' ';
    $plain_list = [4, 5];
    echo show_pointer($plain_list), ' ';
    end($plain_list);
    next($plain_list);
    $plain_list = [];
    $plain_list[] = $turn_index;
    echo show_pointer($plain_list), ' ';
    next($plain_list);
    $plain_list[] = 7;
    echo show_pointer($plain_list), ' ';
    $plain_list = [$turn_index, 8];
    $plain_list[] = 9;
    echo show_pointer($plain_list), "\n";
    // A cast written over the list of the turn before.
    $cast_list = (array) $turn_index;
    echo show_pointer($cast_list), ' ';
    next($cast_list);
    echo show_pointer($cast_list), "\n";
    // A changed copy written over the array a variable holds.
    $source_list = ['a' => 1, 'b' => 2, 'c' => 3];
    if ($turn_index % 2) {
        next($source_list);
    }
    $kept_list = change_item($source_list, 'b', $turn_index);
    echo show_pointer($kept_list), ' ';
    next($kept_list);
    echo show_pointer($kept_list), ' ', show_pointer($source_list), ' ';
    end($source_list);
    next($source_list);
    $kept_list = change_item($source_list, 'c', $turn_index);
    echo show_pointer($kept_list), ' ', show_pointer($source_list), ' ';
    $kept_list = change_item($source_list, 'c', $turn_index);
    echo show_pointer($kept_list), "\n";
    $long_list = [1, 2, 3];
    end($long_list);
    next($long_list);
    $more_list = add_item($long_list, 4);
    echo show_pointer($more_list), ' ', show_pointer($long_list), ' ';
    $long_list[] = 5;
    echo show_pointer($long_list), ' ';
    $long_list = add_item($long_list, 6);
    echo show_pointer($long_list), "\n";
    // Sums.
    $first_list = [1, 2, 3];
    $empty_list = [];
    next($first_list);
    $sum_list = $empty_list + $first_list;
    echo show_pointer($sum_list), ' ';
    $sum_list = $first_list + $empty_list;
    echo show_pointer($sum_list), ' ';
    $sum_list = $first_list + [5 => 6];
    echo show_pointer($sum_list), ' ';
    end($first_list);
    next($first_list);
    $sum_list = $first_list + [5 => 6];
    echo show_pointer($sum_list), ' ';
    $sum_list = $first_list + $empty_list;
    echo show_pointer($sum_list), ' ';
    $first_list += [7 => 8];
    echo show_pointer($first_list), ' ';
    $other_list = $first_list;
    end($other_list);
    next($other_list);
    $shared_list = $other_list;
    $other_list += [9 => 10];
    echo show_pointer($other_list), ' ', show_pointer($shared_list), "\n";
    // Elements taken out at the end, and written after.
    $holed_list = [1, 2, 3, 4];
    end($holed_list);
    unset($holed_list[3]);
    echo show_pointer($holed_list), ' ';
    $holed_list[] = 5;
    echo show_pointer($holed_list), ' ';
    unset($holed_list[4], $holed_list[2]);
    echo show_pointer($holed_list), ' ';
    prev($holed_list);
    echo show_pointer($holed_list), ' ';
    unset($holed_list[0], $holed_list[1]);
    echo show_pointer($holed_list), ' ';
    $holed_list[] = 6;
    echo show_pointer($holed_list), "\n";
    // An array of one element let go of and made again.
    $one_list = [$turn_index];
    next($one_list);
    unset($one_list);
    $next_list = [$turn_index + 1];
    echo show_pointer($next_list), ' ';
    $key_list = ['k' => $turn_index];
    end($key_list);
    next($key_list);
    $key_list = ['k' => $turn_index + 2];
    echo show_pointer($key_list), ' ';
    // A foreach leaves the pointer where it is, and goes over a copy.
    $walked_list = [1, 2, 3];
    next($walked_list);
    foreach ($walked_list as $walked_key => $walked_value) {
        if ($walked_key === 1) {
            $walked_list = [7, 8];
            $walked_list[] = $walked_value;
        }
        echo $walked_value;
    }
    echo ' ', show_pointer($walked_list), ' ';
    foreach ($walked_list as $walked_value) {
        $walked_list[] = $walked_value;
        next($walked_list);
    }
    echo count($walked_list), show_pointer($walked_list), "\n";
}
