<?php
// Epic 20, story 2 with epic 19: calls that read a variable only once their
// other values are worked out (`sprintf` of a plain format, `min`, `max`,
// `in_array`, `array_key_exists`), with variables used with `&` and not,
// changed by a later value, or with no value.
function change_value(&$changed_value, $new_value) { $changed_value = $new_value; return $new_value; }
function format_values($first_value, $second_value) {
    $shared_value = &$first_value;
    echo sprintf('%s-%d', $shared_value, $second_value), ' ';
    echo sprintf('%s-%s', $shared_value, change_value($first_value, 'new')), ' ';
    echo sprintf('%d:%s:%%', $second_value, $second_value = 9), ' ';
    echo sprintf('%s|%s|%s', $shared_value, $second_value, change_value($shared_value, 4)), ' ';
    echo sprintf('%05d %s', $shared_value, change_value($shared_value, 5)), ' ';
    echo min($shared_value, change_value($first_value, 1)), max($second_value, $second_value = 12), ' ';
    echo min($shared_value, $second_value, 3), ' ';
    $list_items = [1, 5, 'new'];
    $shared_list = &$list_items;
    var_dump(in_array($shared_value, $shared_list), in_array('new', $shared_list, true), array_key_exists($shared_value, $list_items));
    echo sprintf('%s,%s', $missing_value, $shared_value), "\n";
    echo sprintf('%s,%s', $shared_value, $missing_value), "\n";
    var_dump(max($missing_value, $shared_value), in_array($missing_value, $shared_list));
    $linked_value = &$empty_value;
    echo sprintf('%s,%d,%s', $linked_value, $shared_value, change_value($empty_value, 'set')), "\n";
}
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    format_values('text', $turn_index);
    format_values($turn_index * 1.5, "7");
}
$global_value = 1;
$global_link = &$global_value;
echo sprintf('%s %s', $global_link, change_value($global_value, 2)), min($global_link, $global_value = 0), "\n";
echo eval('return sprintf("%s %s", $global_link, change_value($global_value, 8)) . max($global_link, 3);'), "\n";
