<?php
// `$this->p = &$r` binds an uninitialized typed property (PHPUnit's
// willReturnReference()); `$r = &$o->p` starts a nullable one as null
// and refuses a non-nullable one.

final class ReferenceHolder
{
    private mixed $heldReference;

    public function __construct(mixed &$givenReference)
    {
        $this->heldReference = &$givenReference;
    }

    public function readHeld(): mixed
    {
        return $this->heldReference;
    }
}

final class TypedHolder
{
    public int $intValue;
    public ?int $maybeValue;
    public array $listValue;
}

$holder = new ReferenceHolder($laterValue);
$laterValue = true;
var_dump($holder->readHeld());

function make_reference_holder(mixed &$givenReference): ReferenceHolder
{
    return new ReferenceHolder($givenReference);
}
$nestedHolder = make_reference_holder($nestedValue);
$nestedValue = 'set later';
var_dump($nestedHolder->readHeld());

$typedHolder = new TypedHolder();
$sourceNumber = 3;
$typedHolder->intValue = &$sourceNumber;
$sourceNumber = 4;
var_dump($typedHolder->intValue);

$maybeReference = &$typedHolder->maybeValue;
var_dump($maybeReference, $typedHolder->maybeValue);
$maybeReference = 7;
var_dump($typedHolder->maybeValue);

$otherHolder = new TypedHolder();
try {
    $intReference = &$otherHolder->intValue;
} catch (Error $caughtError) {
    echo get_class($caughtError), ': ', $caughtError->getMessage(), "\n";
}
try {
    $listReference = &$otherHolder->listValue;
} catch (Error $caughtError) {
    echo get_class($caughtError), ': ', $caughtError->getMessage(), "\n";
}
$otherHolder->listValue[] = 'appended';
var_dump($otherHolder->listValue);
try {
    var_dump($otherHolder->intValue);
} catch (Error $caughtError) {
    echo get_class($caughtError), ': ', $caughtError->getMessage(), "\n";
}
