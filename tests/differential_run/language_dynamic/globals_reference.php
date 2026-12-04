<?php
// $GLOBALS copies, $$name and $GLOBALS[$name] by reference, and
// $GLOBALS in an included file and the functions it declares.
$GLOBALS['y'] = 1;
$c = $GLOBALS;
$c['y'] = 2;
var_dump($y);
function writeInner() {
    $GLOBALS['w'] = [1];
    $GLOBALS['w'][] = 2;
    $copy = $GLOBALS;
    $copy['w'] = 'no';
    return $GLOBALS['w'];
}
var_dump(writeInner(), $w);
$name = 'dyn';
$target = 5;
$$name = &$target;
$target = 6;
var_dump($dyn);
var_dump($GLOBALS['dyn'] = &$target);
include __DIR__ . '/included/globals_writer.inc';
var_dump($fromInclude, readIncluded());
$GLOBALS['obj'] = new stdClass;
$GLOBALS['obj']->prop = 1;
var_dump($obj);
class Dropped {
    function __destruct() {
        $GLOBALS['holder'] = null;
    }
}
$holder = [new Dropped];
$other = new Dropped;
var_dump($holder[0] = &$other);
echo serialize(array_slice(array_keys($GLOBALS), 7)), "\n";
