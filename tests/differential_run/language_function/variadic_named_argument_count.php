<?php
// func_get_args() and func_num_args() leave out the named arguments a
// variadic parameter collects (PHPUnit's mock objects record calls with
// func_get_args()); is_callable($x, true) only checks the syntax.

function collect_variadic($firstValue, ...$restValues)
{
    var_dump(func_num_args(), func_get_args(), $restValues);
}

collect_variadic('foo', 'bar', extraName: 'kuz');
collect_variadic('foo', extraName: 'kuz');
collect_variadic(firstValue: 'only');

function fixed_parameters($firstValue, $secondValue = 'default')
{
    var_dump(func_num_args(), func_get_args());
}

fixed_parameters(secondValue: 'second', firstValue: 'first');

var_dump(is_callable('Missing\\Name::class', true));
var_dump(is_callable('Missing\\Name::class'));
var_dump(is_callable('', true));
var_dump(is_callable(['MissingClass', 'missingMethod'], true));
var_dump(is_callable(['MissingClass', 'missingMethod']));
var_dump(is_callable([new stdClass(), 'missingMethod'], true));
var_dump(is_callable(['MissingClass'], true));
var_dump(is_callable([1, 'missingMethod'], true));
var_dump(is_callable(['MissingClass', 2], true));
var_dump(is_callable(42, true));
var_dump(is_callable(new stdClass(), true));
var_dump(is_callable(static fn () => 1, true));
