<?php
// A built-in function calls a private method callable with the scope of
// the code that called it (json-schema's array_map([$this, 'encodePath'])).
class PrivateCallbackHolder
{
    private function doubleValue($inputValue)
    {
        return $inputValue * 2;
    }

    private static function compareValues($leftValue, $rightValue)
    {
        return $leftValue <=> $rightValue;
    }

    public function mapValues()
    {
        return array_map([$this, 'doubleValue'], [1, 2]);
    }

    public function sortValues()
    {
        $valueItems = [3, 1, 2];
        usort($valueItems, [self::class, 'compareValues']);
        return $valueItems;
    }

    public function callWithName()
    {
        return call_user_func([$this, 'doubleValue'], 21);
    }
}

$callbackHolder = new PrivateCallbackHolder();
var_dump($callbackHolder->mapValues(), $callbackHolder->sortValues(), $callbackHolder->callWithName());
