<?php
$includer_value = "top level";
var_dump(include __DIR__ . '/included/shared_scope.inc');
var_dump($created_value);
function include_in_function()
{
    $includer_value = "inside a function";
    $result_value = include __DIR__ . '/included/shared_scope.inc';
    var_dump($result_value, $created_value);
}
include_in_function();
var_dump(include __DIR__ . '/included/no_return.inc');
