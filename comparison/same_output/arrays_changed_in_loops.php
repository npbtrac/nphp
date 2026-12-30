<?php
// Arrays that change in the loop by reference that walks them: PHP says
// where the loop goes on, also where that leaves elements out.
function create_array($is_table, $empty_places)
{
    $made_array = $is_table
        ? ['a' => 0, 'b' => 1, 'c' => 2, 'd' => 3, 'e' => 4, 'f' => 5]
        : [0, 1, 2, 3, 4, 5];
    foreach ($empty_places as $empty_place) {
        unset($made_array[$is_table ? 'abcdef'[$empty_place] : $empty_place]);
    }
    return $made_array;
}

$new_lists = [[], ['x'], ['x', 'y', 'z']];
foreach ([false, true] as $is_table) {
    foreach ([[], [1], [3], [5], [1, 2], [2, 4], [0, 3]] as $empty_places) {
        foreach ([1, 3, 5] as $changed_at) {
            foreach ([0, 1, 2, 4] as $offset) {
                foreach ([0, 1, 2, 6] as $length) {
                    foreach ($new_lists as $new_list) {
                        // The third way shares the array with a variable. PHP
                        // closes the places taken out of a table it copies.
                        foreach ($is_table && $empty_places ? [0, 1] : [0, 1, 2] as $way) {
                            $walked = create_array($is_table, $empty_places);
                            if ($way === 2) {
                                $kept = $walked;
                            }
                            $turns = 0;
                            foreach ($walked as &$value) {
                                echo $value, ' ';
                                if (++$turns > 12) {
                                    break;
                                }
                                if ($value === $changed_at) {
                                    if ($way === 1) {
                                        $removed = array_splice($walked, $offset, $length, $new_list);
                                    } else {
                                        array_splice($walked, $offset, $length, $new_list);
                                    }
                                }
                            }
                            unset($value);
                            echo count($walked), $way === 2 ? count($kept) : '', "\n";
                        }
                    }
                }
            }
        }
    }
}

foreach ([false, true] as $is_table) {
    foreach ([[], [1], [3], [5], [1, 2], [2, 4], [0, 3]] as $empty_places) {
        foreach ([0, 1, 2, 3, 4, 5] as $changed_at) {
            foreach ([0, 1, 2, 3, 4, 5] as $way) {
                $walked = create_array($is_table, $empty_places);
                $turns = 0;
                foreach ($walked as &$value) {
                    echo $value, ' ';
                    if (++$turns > 12) {
                        break;
                    }
                    if ($value !== $changed_at) {
                        continue;
                    }
                    if ($way === 0) {
                        array_shift($walked);
                    } elseif ($way === 1) {
                        array_unshift($walked, 'x', 'y');
                    } elseif ($way === 2) {
                        array_pop($walked);
                    } elseif ($way === 3) {
                        array_push($walked, 'x');
                    } elseif ($way === 4) {
                        array_shift($walked);
                        array_unshift($walked, 'x');
                    } else {
                        array_shift($walked);
                        array_shift($walked);
                    }
                }
                unset($value);
                echo current($walked), "\n";
            }
        }
    }
}

// Two loops in one array.
$walked = [1, 2, 3, 4, 5, 6];
$turns = 0;
foreach ($walked as &$first) {
    foreach ($walked as &$second) {
        echo $first, $second, ' ';
        if (++$turns > 30) {
            break 2;
        }
        if ($second === 3) {
            array_splice($walked, 1, 2);
        } elseif ($second === 5) {
            array_splice($walked, 0, 1, [7, 8]);
        }
    }
    echo "\n";
}
unset($first, $second);
echo "\n";
foreach ($walked as $value) {
    echo $value, ' ';
}
echo "\n";
