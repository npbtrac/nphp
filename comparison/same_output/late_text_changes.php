<?php
// Epic 20, story 4 with epic 19: calls that change strings and round
// numbers, with variables used with `&` and not, changed by a later value,
// or with no value. A list written in `implode` is joined with no array
// made only where none of its variables is used with `&`.
function change_value(&$changed_value, $new_value) { $changed_value = $new_value; return $new_value; }
function change_texts($first_value, $second_value) {
    $plain_value = $second_value;
    $shared_value = &$first_value;
    echo implode(', ', [$plain_value, 7, 'end']), ' ', implode([$plain_value, $plain_value]), ' ';
    echo implode(', ', [$shared_value, $plain_value]), ' ', implode('-', [$first_value, $shared_value, 3]), ' ';
    echo implode(',', [$shared_value, change_value($first_value, 'new'), $first_value]), ' ';
    echo implode(',', [$plain_value, $plain_value = 'later', $plain_value]), ' ';
    echo str_replace($shared_value, change_value($first_value, 'old'), 'a new day'), ' ';
    echo str_pad($shared_value, change_value($second_value, 6), '*', STR_PAD_LEFT), $second_value, ' ';
    echo trim($shared_value, change_value($shared_value, 'o')), ' ', str_repeat($shared_value, $second_value), ' ';
    echo ucfirst($shared_value), strtoupper($shared_value), strrev($shared_value . $plain_value), ' ';
    echo substr(ltrim($shared_value, $first_value), 0), strtr($plain_value, $shared_value, change_value($first_value, 'e')), "\n";
    $list_items = explode(',', "x,$shared_value,z");
    $shared_list = &$list_items;
    echo implode($shared_value, $shared_list), implode($shared_value, change_value($list_items, [1, 2.5, null])), ' ';
    echo round(change_value($first_value, 2.345), $second_value = 1), round($shared_value, $second_value), ' ';
    echo abs($shared_value), floor($shared_value), intdiv(change_value($second_value, 17), 5), $second_value, "\n";
    echo implode(', ', [$missing_value, $shared_value]), implode(', ', [$plain_value, $missing_value]), "\n";
    $linked_value = &$empty_value;
    echo implode('|', [$linked_value, change_value($empty_value, 'set'), $linked_value]), "\n";
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    change_texts('text', $turn_index);
    change_texts($turn_index * 1.5, 'plain');
}
$global_value = 'one';
$global_link = &$global_value;
echo implode(' ', [$global_link, change_value($global_value, 'two'), $global_link]), "\n";
echo eval('return implode(" ", [$global_link, $global_value = "three", $global_link]) . strtoupper($global_link);'), "\n";
