<?php
// get_object_vars() called back by a built-in function (array_map(),
// call_user_func()) sees the properties the global scope sees.
class VarsHolder
{
    public $shownValue = 1;
    protected $hiddenValue = 2;
    private $secretValue = 3;
}
$holderItems = [new VarsHolder(), (object) ['dynamicKey' => 'x', 'otherKey' => [1, 2]]];
$holderItems[0]->addedValue = 'added';
var_dump(array_map('get_object_vars', $holderItems));
var_dump(call_user_func('get_object_vars', $holderItems[1]));
var_dump(array_column(array_map('get_object_vars', $holderItems), 'shownValue'));
