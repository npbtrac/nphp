<?php
// DOMElement's methods: attributes (plain, namespaced, nodes, ids),
// namespace declarations, toggleAttribute() and insertAdjacent*().

function show($label, $value)
{
    echo $label, ': ';
    var_dump($value);
}

function attempt($label, callable $operation)
{
    try {
        show($label, $operation());
    } catch (Throwable $error) {
        echo $label, ': ', get_class($error), ' ', $error->getCode(), ' ', $error->getMessage(), "\n";
    }
}

$document = new DOMDocument();
$document->loadXML('<root xmlns:p="urn:p" a="1" p:b="2"><child id="c"/><p:item/></root>');
$root = $document->documentElement;

show('getAttribute a', $root->getAttribute('a'));
show('getAttribute p:b', $root->getAttribute('p:b'));
show('getAttribute xmlns:p', $root->getAttribute('xmlns:p'));
show('getAttribute missing', $root->getAttribute('missing'));
show('getAttributeNS', $root->getAttributeNS('urn:p', 'b'));
show('getAttributeNS xmlns', $root->getAttributeNS('http://www.w3.org/2000/xmlns/', 'p'));
show('getAttributeNames', $root->getAttributeNames());
show('hasAttribute a', $root->hasAttribute('a'));
show('hasAttribute xmlns:p', $root->hasAttribute('xmlns:p'));
show('hasAttribute nope', $root->hasAttribute('nope'));
show('hasAttributeNS', $root->hasAttributeNS('urn:p', 'b'));
show('hasAttributeNS nope', $root->hasAttributeNS('urn:x', 'b'));

$attribute = $root->setAttribute('c', 'three');
show('setAttribute returns', get_class($attribute) . ' ' . $attribute->name . '=' . $attribute->value);
show('setAttribute xmlns:p', $root->setAttribute('xmlns:p', 'urn:other'));
show('setAttribute xmlns', $root->setAttribute('xmlns', 'urn:default'));
attempt('setAttribute empty', fn () => $root->setAttribute('', 'x'));
attempt('setAttribute invalid', fn () => $root->setAttribute('1bad', 'x'));
echo $document->saveXML(), "\n";

$root->setAttributeNS('urn:q', 'q:d', 'four');
$root->setAttributeNS('urn:p', 'p:e', 'five');
$root->setAttributeNS(null, 'plain', 'six');
attempt('setAttributeNS no prefix uri', fn () => $root->setAttributeNS('', 'x:y', 'z'));
attempt('setAttributeNS empty', fn () => $root->setAttributeNS('urn:q', '', 'z'));
attempt('setAttributeNS xml', fn () => $root->setAttributeNS('urn:wrong', 'xml:lang', 'en'));
echo $document->saveXML(), "\n";

$node = $root->getAttributeNode('a');
show('getAttributeNode', $node->nodeName . '=' . $node->nodeValue);
show('getAttributeNode missing', $root->getAttributeNode('missing'));
$namespaceNode = $root->getAttributeNode('xmlns:p');
show('namespace node', get_class($namespaceNode) . ' ' . $namespaceNode->nodeName . ' ' . $namespaceNode->nodeValue);
show('getAttributeNodeNS', $root->getAttributeNodeNS('urn:q', 'd')->value);
show('getAttributeNodeNS xmlns', get_class($root->getAttributeNodeNS('http://www.w3.org/2000/xmlns/', 'p')));
show('getAttributeNodeNS missing', $root->getAttributeNodeNS('urn:q', 'nope'));

$newAttribute = $document->createAttribute('z');
$newAttribute->value = 'zed';
show('setAttributeNode new', $root->setAttributeNode($newAttribute));
$replacement = $document->createAttribute('z');
$replacement->value = 'zed2';
show('setAttributeNode replace', $root->setAttributeNode($replacement)->value);
show('setAttributeNode same', $root->setAttributeNode($replacement));
$holder = $document->createElement('holder');
$holder->setAttributeNS('urn:q', 'q:d', 'replaced');
$namespaced = $holder->removeAttributeNode($holder->getAttributeNodeNS('urn:q', 'd'));
show('setAttributeNodeNS', $root->setAttributeNodeNS($namespaced)->value);
$other = new DOMDocument();
$foreign = $other->createAttribute('f');
attempt('setAttributeNode wrong document', fn () => $root->setAttributeNode($foreign));
show('removeAttributeNode', $root->removeAttributeNode($replacement)->name);
attempt('removeAttributeNode not found', fn () => $root->removeAttributeNode($replacement));

show('removeAttribute a', $root->removeAttribute('a'));
show('removeAttribute missing', $root->removeAttribute('missing'));
show('removeAttribute xmlns:p', $root->removeAttribute('xmlns:p'));
$root->removeAttributeNS('urn:q', 'd');
echo $document->saveXML(), "\n";

$child = $document->getElementsByTagName('child')->item(0);
attempt('setIdAttribute missing', fn () => $child->setIdAttribute('nope', true));
$child->setIdAttribute('id', true);
show('isId', $child->getAttributeNode('id')->isId());
$child->setIdAttributeNode($child->getAttributeNode('id'), false);
show('isId after node', $child->getAttributeNode('id')->isId());
$child->setAttributeNS('urn:i', 'i:key', 'k');
$child->setIdAttributeNS('urn:i', 'key', true);
show('isId NS', $child->getAttributeNodeNS('urn:i', 'key')->isId());
attempt('setIdAttributeNode not found', fn () => $child->setIdAttributeNode($root->getAttributeNode('c'), true));

show('toggle add', $child->toggleAttribute('flag'));
show('toggle remove', $child->toggleAttribute('flag'));
show('toggle force true', $child->toggleAttribute('flag', true));
show('toggle force true again', $child->toggleAttribute('flag', true));
show('toggle force false', $child->toggleAttribute('flag', false));
show('toggle xmlns', $child->toggleAttribute('xmlns:t'));
attempt('toggle invalid', fn () => $child->toggleAttribute('1bad'));
echo $document->saveXML($child), "\n";

$element = new DOMElement('made', 'text');
show('constructed', $element->nodeName . ' ' . $element->textContent);
$namespacedElement = new DOMElement('n:made', null, 'urn:n');
show('constructed ns', $namespacedElement->namespaceURI . ' ' . $namespacedElement->prefix);
attempt('construct prefix without uri', fn () => new DOMElement('n:made'));
attempt('construct invalid', fn () => new DOMElement('1bad'));

$first = $document->createElement('first');
$root->insertAdjacentElement('afterbegin', $first);
$last = $document->createElement('last');
show('beforeend', $root->insertAdjacentElement('beforeend', $last)->nodeName);
$before = $document->createElement('before');
$first->insertAdjacentElement('beforebegin', $before);
$after = $document->createElement('after');
$first->insertAdjacentElement('afterend', $after);
$root->insertAdjacentText('beforeend', 'tail');
$first->insertAdjacentText('afterbegin', 'inside');
attempt('insertAdjacentElement bad position', fn () => $root->insertAdjacentElement('middle', $document->createElement('x')));
attempt('insertAdjacentText bad position', fn () => $root->insertAdjacentText('middle', 'x'));
$detached = $document->createElement('detached');
show('beforebegin without parent', $detached->insertAdjacentElement('beforebegin', $document->createElement('y')));
$imported = $other->createElement('imported');
$root->insertAdjacentElement('beforeend', $imported);
show('adopted', $imported->ownerDocument === $document);
echo $document->saveXML(), "\n";
