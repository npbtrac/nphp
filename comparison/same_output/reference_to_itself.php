<?php
// Steps left over from a function must not end up in the one after it, and
// a variable linked to itself stays as it is.
function read_number(int &$given) { $copied = $given; }
function give_nothing() { return; }
function give_constant() { return 4; }
function link_itself(&$given) { $given = &$given; return $given; }
function link_given(&$first, &$second) { $first = &$second; $first = 9; return $first; }
function link_in_loop(&$given) {
    foreach ([1, 2] as $added) {
        $given = &$given;
        $given += $added;
    }
}
for ($turn = 0; $turn < 3; $turn++) {
    $number = $turn;
    $other = 5;
    read_number($number);
    echo give_nothing($number, 1, 2), give_constant(7, 8, 9), "\n";
    echo link_itself($number), ' ', $number, "\n";
    link_in_loop($number);
    echo link_given($number, $other), ' ', $number, ' ', $other, "\n";
    echo link_itself($missing) ?? 'null', "\n";
    unset($missing);
}
eval('function read_there(int &$given) { $copied = $given; } function nothing_there() { return; }
    function linked_there(&$given) { $given = &$given; return $given; }');
foreach ([5, 6] as $number) {
    read_there($number);
    nothing_there($number, $unknown);
    nothing_there();
    echo linked_there($number), "\n";
}
