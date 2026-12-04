<?php
// unserialize() with plain property names (as __serialize() returning
// get_object_vars() writes them, without __unserialize()): a name that is
// a declared protected or private property goes to that property, as
// php-src's object_properties_load() does (PHPUnit's ExceptionWrapper
// crosses processes this way).
class BaseRecord
{
    private $basePrivate = 'base default';
    protected $baseProtected = 'base protected default';
}

class PlainRecord extends BaseRecord
{
    public $publicValue = 'public default';
    protected $protectedValue = 'protected default';
    private $privateValue = 'private default';

    public function __serialize(): array
    {
        return get_object_vars($this);
    }

    public function describeRecord(): array
    {
        return [$this->publicValue, $this->protectedValue, $this->privateValue, $this->baseProtected];
    }
}

class WrappedError extends RuntimeException
{
    protected $className;

    public function __construct(Throwable $innerError)
    {
        parent::__construct($innerError->getMessage(), 7);
        $this->className = get_class($innerError);
    }

    public function __serialize(): array
    {
        return get_object_vars($this);
    }

    public function getClassName(): string
    {
        return $this->className;
    }
}

$text = 'O:11:"PlainRecord":5:{s:11:"publicValue";s:1:"a";s:14:"protectedValue";s:1:"b";s:12:"privateValue";s:1:"c";s:13:"baseProtected";s:1:"d";s:11:"basePrivate";s:1:"e";}';
$record = unserialize($text);
var_dump($record->describeRecord());
var_dump(str_replace("\0", '~', print_r($record, true)));

$mangledText = 'O:11:"PlainRecord":2:{s:17:"' . "\0*\0" . 'protectedValue";s:1:"m";s:25:"' . "\0PlainRecord\0" . 'privateValue";s:1:"n";}';
var_dump(unserialize($mangledText)->describeRecord());

$copy = unserialize(serialize(new PlainRecord()));
var_dump($copy->describeRecord());

$error = unserialize(serialize(new WrappedError(new LogicException('inner'))));
var_dump($error->getClassName(), $error->getMessage(), $error->getCode());
