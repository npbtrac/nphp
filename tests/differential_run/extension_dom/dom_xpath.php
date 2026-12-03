<?php
// DOMXPath: queries, scalar results, namespaces, PHP functions and quote().
$document = new DOMDocument();
$document->loadXML('<root xmlns:a="urn:a"><item id="1">one</item><item id="2">two</item><a:item>three</a:item></root>');
$xpath = new DOMXPath($document);
$itemList = $xpath->query('//item');
var_dump($itemList->length);
foreach ($itemList as $itemIndex => $itemNode) {
    echo $itemIndex, ' ', $itemNode->nodeName, ' ', $itemNode->textContent, "\n";
}
var_dump($xpath->evaluate('count(//item)'));
var_dump($xpath->evaluate('string(//item[2])'));
var_dump($xpath->evaluate('1 = 1'));
var_dump($xpath->evaluate('//item')->length);
var_dump($xpath->query('count(//item)')->length);
var_dump($xpath->query('//a:item')->item(0)->textContent);
var_dump($xpath->registerNamespace('b', 'urn:a'));
var_dump($xpath->query('//b:item')->length);
var_dump($xpath->registerNodeNamespaces, $xpath->document === $document);
$rootNode = $document->documentElement;
var_dump($xpath->query('item', $rootNode)->length);
var_dump($xpath->query('item[1]', $rootNode)->item(0) === $itemList->item(0));
foreach ($xpath->query('namespace::*', $rootNode) as $namespaceNode) {
    echo get_class($namespaceNode), ' ', $namespaceNode->nodeName, ' ', $namespaceNode->nodeValue, "\n";
}
$xpath->registerNamespace('php', 'http://php.net/xpath');
$xpath->registerPhpFunctions();
var_dump($xpath->evaluate('php:functionString("strtoupper", //item[1])'));
var_dump($xpath->query('//item[php:functionString("strlen", .) = 3]')->length);
$xpath->registerPhpFunctions(['ucfirst']);
try {
    $xpath->evaluate('php:functionString("strtoupper", "x")');
} catch (Error $callbackError) {
    echo get_class($callbackError), ': ', $callbackError->getMessage(), "\n";
}
$xpath->registerPhpFunctionNS('urn:my', 'twice', fn ($textValue) => $textValue . $textValue);
$xpath->registerNamespace('my', 'urn:my');
var_dump($xpath->evaluate('my:twice("ab")'));
$xpath->registerPhpFunctionNS('urn:my', 'fail', function () {
    throw new RuntimeException('from callback');
});
try {
    $xpath->evaluate('my:fail()');
} catch (RuntimeException $callbackException) {
    echo $callbackException->getMessage(), "\n";
}
var_dump(DOMXPath::quote('plain'), DOMXPath::quote("it's"), DOMXPath::quote('say "hi"'), DOMXPath::quote("both ' and \""));
var_dump(@$xpath->query('//['));
try {
    clone $xpath;
} catch (Error $cloneError) {
    echo $cloneError->getMessage(), "\n";
}
