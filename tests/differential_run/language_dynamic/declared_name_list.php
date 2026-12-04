<?php
// get_declared_classes(), get_declared_interfaces(),
// get_declared_traits(), get_defined_functions() and
// get_defined_constants(), as PHPUnit's test loader and
// sebastian/global-state use them.

interface ListedInterface {}
trait ListedTrait {}
class ListedClass implements ListedInterface { use ListedTrait; }
enum ListedEnum {}

$classesBefore = get_declared_classes();
class_alias('ListedClass', 'ListedAlias');
class LaterClass {}
var_dump(array_values(array_diff(get_declared_classes(), $classesBefore)));
$lastClasses = array_slice(get_declared_classes(), -4);
sort($lastClasses);
var_dump($lastClasses);
var_dump(end(get_declared_interfaces()) === 'ListedInterface');
var_dump(in_array('ListedTrait', get_declared_traits(), true));
var_dump(in_array('ListedInterface', get_declared_classes(), true));
var_dump(in_array('Traversable', get_declared_interfaces(), true));
var_dump(in_array('stdClass', get_declared_classes(), true));

function listed_first_function() {}
function Listed_Second_Function() {}
$functionList = get_defined_functions();
var_dump(array_keys($functionList));
var_dump($functionList['user']);
var_dump(in_array('strlen', $functionList['internal'], true));
var_dump(in_array('class_exists', $functionList['internal'], true));
var_dump(in_array('listed_first_function', $functionList['internal'], true));

define('LISTED_DEFINED', 1);
const LISTED_CONSTANT = [2];
$constantList = get_defined_constants(true);
var_dump($constantList['user']);
var_dump(array_key_first($constantList));
var_dump(array_slice($constantList['Core'], 0, 3));
var_dump($constantList['pcre']['PREG_SPLIT_NO_EMPTY']);
$flatList = get_defined_constants();
var_dump(array_slice($flatList, 0, 2));
var_dump($flatList['LISTED_CONSTANT'], $flatList['E_ALL'], $flatList['PHP_EOL']);
var_dump(isset($flatList['PHP_VERSION']), isset($flatList['STDIN']));
