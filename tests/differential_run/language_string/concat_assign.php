<?php
// `.=` appends in place when the string isn't shared, and copies it when
// it is: every other holder keeps its value.

$text = 'a';
$copy = $text;
$text .= 'b';
$text .= 'c';
var_dump($text, $copy);

$text .= $text;
var_dump($text);

$result = ($text .= '!');
$text .= '?';
var_dump($result, $text);

// Through a reference, a global, a static and a closure's binding.
$target = 'x';
$alias = &$target;
$alias .= 'y';
$target .= 'z';
var_dump($target, $alias);

function appendGlobal(): void
{
    global $globalText;
    $globalText .= 'g';
}
$globalText = 'start-';
appendGlobal();
appendGlobal();
var_dump($globalText);

function appendStatic(): string
{
    static $staticText = '';
    $staticText .= 's';
    return $staticText;
}
appendStatic();
$staticCopy = appendStatic();
appendStatic();
var_dump($staticCopy, appendStatic());

$closureText = 'c';
$appendClosure = function () use (&$closureText) {
    $closureText .= '+';
};
$appendClosure();
$appendClosure();
var_dump($closureText);

// Array elements and properties.
$list = ['k' => 'v', 'n' => 1];
$listCopy = $list;
$list['k'] .= 'w';
$list['n'] .= 'x';
$list['new'] ??= '';
$list['new'] .= 'fresh';
var_dump($list, $listCopy);

class Holder
{
    public string $typedText = 't';
    public $plainText = 'p';
    public array $parts = ['a' => ''];
}
$holder = new Holder();
$heldCopy = $holder->typedText;
$holder->typedText .= '1';
$holder->plainText .= '2';
$holder->parts['a'] .= '3';
$holder->parts['a'] .= '4';
var_dump($holder, $heldCopy);

// The right side converted first (with its warnings and __toString()).
class Label
{
    public function __toString(): string
    {
        return '<label>';
    }
}
$mixed = 'm';
$mixed .= new Label();
$mixed .= 12;
$mixed .= 1.5;
$mixed .= true;
$mixed .= null;
var_dump($mixed);

// An object on the left is converted, and the variable becomes a string.
$labelObject = new Label();
$labelObject .= $labelObject;
var_dump($labelObject);
$labelAlias = new Label();
$labelReference = &$labelAlias;
$labelReference .= '!';
var_dump($labelAlias);

$number = 5;
$number .= '0';
var_dump($number);

$arrayValue = [1];
$arrayValue .= 'x';
var_dump($arrayValue);

$fresh .= 'undefined before';
var_dump($fresh);

// A long build stays linear: 200,000 appends.
$built = '';
for ($index = 0; $index < 200000; $index++) {
    $built .= 'x';
}
var_dump(strlen($built));

function buildLocal(int $count): string
{
    $local = '';
    for ($index = 0; $index < $count; $index++) {
        $local .= chr(65 + $index % 26);
    }
    return $local;
}
var_dump(md5(buildLocal(100000)));
