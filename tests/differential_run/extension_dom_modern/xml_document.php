<?php
// Dom\XMLDocument: parsing, namespaces, serialization and tree edits.

$document = Dom\XMLDocument::createFromString(
    '<root xmlns="urn:root" xmlns:a="urn:a"><a:item a:key="1">one &amp; two</a:item><plain/></root>'
);
echo $document->saveXml(), "\n";
$root = $document->documentElement;
var_dump(get_class($root), $root->namespaceURI, $root->localName, $root->tagName);
$item = $root->firstElementChild;
var_dump($item->prefix, $item->namespaceURI, $item->getAttribute('a:key'), $item->getAttribute('key'));
var_dump($item->getAttributeNS('urn:a', 'key'), $item->getAttributeNS(null, 'key'));
var_dump($item->hasAttribute('a:key'), $item->getAttributeNode('missing'));

// Attributes keep qualified names; setAttributeNS uses the namespace map.
$item->setAttribute('plain', 'x');
$item->setAttributeNS('urn:b', 'b:other', 'y');
var_dump($item->getAttributeNames());
$item->removeAttribute('plain');
$item->toggleAttribute('flag');
echo $document->saveXml($item), "\n";

// New nodes, namespace lookups.
$child = $document->createElementNS('urn:c', 'c:child');
$root->appendChild($child);
var_dump($child->lookupNamespaceURI('c'), $child->lookupPrefix('urn:a'), $root->isDefaultNamespace('urn:root'));
var_dump($child->lookupNamespaceURI('xml'), $child->lookupNamespaceURI(null));
echo $document->saveXml(), "\n";

// innerHTML / outerHTML on XML.
var_dump($root->innerHTML);
$holder = $root->appendChild($document->createElement('holder'));
$holder->innerHTML = '<y attribute="1">text</y><!-- note -->';
var_dump($holder->outerHTML);
try {
    $holder->innerHTML = '<unclosed>';
} catch (DOMException $exception) {
    var_dump($exception->getMessage(), $exception->code);
}

// Namespace info.
foreach ($item->getInScopeNamespaces() as $namespace_info) {
    var_dump($namespace_info->prefix, $namespace_info->namespaceURI);
}

// Rename and clone.
$plain = $root->getElementsByTagName('plain')->item(0);
$plain->rename('urn:root', 'renamed');
$copy = $root->cloneNode(true);
echo $document->saveXml($copy), "\n";

// Import into another document.
$other = Dom\XMLDocument::createEmpty();
$other->appendChild($other->importNode($item, true));
echo $other->saveXml(), "\n";
var_dump($document->implementation === $document->implementation);
