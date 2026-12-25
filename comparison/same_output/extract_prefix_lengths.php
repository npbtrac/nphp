<?php
// `extract` with a prefix: two prefixes of one length, one after the
// other at the same call, find each its own variables; so do prefixes of
// other lengths, the same keys with no prefix, and the flags that add
// the prefix only to some keys.
function take_with($given_items, $name_prefix, $flag_number)
{
    $one_first = 'kept';
    $two_first = 'kept';
    $first = 'plain';
    $taken_count = extract($given_items, $flag_number, $name_prefix);
    echo $taken_count, ':', $first, ' ', $one_first, ' ', $two_first, ' ';
    echo $one_second ?? '-', ' ', $two_second ?? '-', ' ', $second ?? '-', ' ';
    echo $one_0 ?? '-', ' ', $two_0 ?? '-', ' ', $three_first ?? '-', ' ', $o_first ?? '-', "\n";
}
$given_items = ['first' => 1, 'second' => 2, 7];
foreach ([EXTR_PREFIX_ALL, EXTR_PREFIX_SAME, EXTR_PREFIX_INVALID, EXTR_PREFIX_IF_EXISTS] as $flag_number) {
    foreach (['one', 'two', 'one', 'three', 'o', 'two', 'one'] as $name_prefix) {
        take_with($given_items, $name_prefix, $flag_number);
        $given_items['first']++;
    }
}
// The same in the script's own code, where the variables stay.
$script_items = ['alpha' => 'a', 'gamma' => 'c'];
foreach (['abc', 'xyz', 'abc', 'xyz', 'ab'] as $name_prefix) {
    $script_items['alpha'] .= '+';
    echo extract($script_items, EXTR_PREFIX_ALL, $name_prefix), ' ';
    echo $abc_alpha ?? '-', ' ', $xyz_alpha ?? '-', ' ', $ab_alpha ?? '-', ' ', $abc_gamma ?? '-', "\n";
}
