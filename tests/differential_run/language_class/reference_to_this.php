<?php
// `$target =& $this` binds a new reference holding the object, as
// react/promise does before handing a closure `use (&$target)`.
class SettlingPromise
{
    public $settledValue;

    public function runSettler()
    {
        $promiseTarget =& $this;
        $settleCallback = static function ($givenValue) use (&$promiseTarget) {
            if ($promiseTarget !== null) {
                $promiseTarget->settledValue = $givenValue;
                $promiseTarget = null;
            }
        };
        $settleCallback(42);
        $settleCallback(43);
        var_dump($promiseTarget, $this->settledValue, $this instanceof SettlingPromise);
    }
}

(new SettlingPromise())->runSettler();
