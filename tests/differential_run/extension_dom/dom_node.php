<?php
// DOMNode's methods and the small node classes (ext/dom's node.c,
// characterdata.c, text.c, attr.c, domimplementation.c, ...).

$doc = new DOMDocument();
$doc->loadXML('<root xmlns:p="urn:p"><a id="1">one</a><p:b>two</p:b><!--c--></root>');
$root = $doc->documentElement;

// Appending, inserting, replacing and removing.
$text = new DOMText('tail');
var_dump($root->appendChild($text) === $text);
$first = $root->firstChild;
$new = $doc->createElement('new');
var_dump($root->insertBefore($new, $first) === $new);
var_dump($root->firstChild->nodeName);
$old = $root->replaceChild(new DOMComment('replaced'), $new);
var_dump($old->nodeName, $old->parentNode);
$removed = $root->removeChild($root->lastChild);
var_dump($removed->nodeValue, $removed->parentNode);
echo $doc->saveXML();

// Errors.
try {
    $root->removeChild($old);
} catch (DOMException $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), ' (', $exception->getCode(), ")\n";
}
try {
    $root->appendChild($root);
} catch (DOMException $exception) {
    echo $exception->getMessage(), "\n";
}
$other = new DOMDocument();
try {
    $root->appendChild($other->createElement('x'));
} catch (DOMException $exception) {
    echo $exception->getMessage(), "\n";
}
$doc->strictErrorChecking = false;
var_dump(@$root->appendChild($other->createElement('x')));
$doc->strictErrorChecking = true;

// Text merging and fragments.
$frag = $doc->createDocumentFragment();
var_dump($frag->appendXML('<x>1</x><y/>text'));
$root->appendChild($frag);
$root->appendChild($doc->createTextNode('a'));
$root->appendChild($doc->createTextNode('b'));
var_dump($root->childNodes->length);
$root->normalize();
var_dump($root->childNodes->length, $root->lastChild->nodeValue);

// Queries.
var_dump($root->hasChildNodes(), $root->hasAttributes(), $root->firstChild->hasAttributes());
var_dump($root->lookupNamespaceURI('p'), $root->lookupPrefix('urn:p'), $root->isDefaultNamespace('urn:p'));
var_dump($root->firstChild->getNodePath(), $root->getLineNo());
var_dump($root->isSameNode($doc->documentElement), $root->contains($root->firstChild), $root->firstChild->contains($root));
var_dump($root->firstChild->getRootNode() === $doc);
var_dump($root->compareDocumentPosition($root->firstChild), $root->firstChild->compareDocumentPosition($root));
var_dump($root->isSupported('XML', '1.0'), $root->isSupported('Core', '2.0'));

// Cloning and equality.
$clone = $root->cloneNode(true);
var_dump($clone->isEqualNode($root), $clone->parentNode, $clone->ownerDocument === $doc);
$shallow = $root->cloneNode();
var_dump($shallow->isEqualNode($root), $shallow->childNodes->length);
$copy = clone $root->firstChild;
var_dump($copy->nodeName, $copy->parentNode);
$docCopy = clone $doc;
var_dump($docCopy->saveXML() === $doc->saveXML(), $docCopy->documentElement === $doc->documentElement);

// Character data.
$t = $doc->createTextNode('héllo world');
var_dump($t->substringData(1, 4), $t->length);
$t->insertData(5, ',');
$t->appendData('!');
$t->deleteData(0, 1);
$t->replaceData(0, 4, 'J');
var_dump($t->data);
try {
    $t->substringData(100, 1);
} catch (DOMException $exception) {
    echo $exception->getMessage(), "\n";
}
$root->appendChild($t);
$tail = $t->splitText(3);
var_dump($t->data, $tail->data, $tail->previousSibling === $t);
var_dump($doc->createTextNode('  ')->isWhitespaceInElementContent());

// Constructors.
$attr = new DOMAttr('name', 'value');
var_dump($attr->name, $attr->value, $attr->isId());
$pi = new DOMProcessingInstruction('php', 'echo 1;');
var_dump($pi->target, $pi->data);
$cdata = new DOMCdataSection('a<b');
var_dump($cdata->nodeName, $cdata->data);
$ref = new DOMEntityReference('amp');
var_dump($ref->nodeName);
try {
    new DOMAttr('bad name');
} catch (DOMException $exception) {
    echo $exception->getMessage(), "\n";
}

// DOMImplementation.
$impl = new DOMImplementation();
var_dump($impl->hasFeature('xml', ''));
$type = $impl->createDocumentType('html', '-//W3C//DTD XHTML 1.0 Strict//EN', 'http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd');
$newDoc = $impl->createDocument('urn:n', 'n:root', $type);
echo $newDoc->saveXML();
var_dump($newDoc->doctype->name, $type->ownerDocument === $newDoc);

// Canonicalization.
var_dump($doc->documentElement->firstChild->C14N());
var_dump($doc->C14N(true, false, ['query' => '//a']));

// Identity after removal and freeing the document.
$kept = $doc->documentElement->firstChild;
unset($doc, $root);
var_dump($kept->nodeName, $kept->ownerDocument->documentElement->nodeName);

try {
    serialize(new DOMText('e'));
} catch (Exception $exception) {
    echo $exception->getMessage(), "\n";
}
