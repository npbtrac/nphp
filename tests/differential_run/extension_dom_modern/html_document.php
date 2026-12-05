<?php
// Dom\HTMLDocument: the HTML5 parser and serializer, selectors, classList.

$document = Dom\HTMLDocument::createFromString(
    '<!DOCTYPE html><html><head><title>Title</title></head><body>'
    . '<p class="a b" id="first">Hi <b>there</b>&nbsp;!</p>'
    . '<ul><li>1<li>2<li class="b">3</ul>'
    . '<svg viewBox="0 0 1 1"><circle r="1"/></svg>'
    . '<template><span>t</span></template>'
    . '</body></html>',
    LIBXML_NOERROR
);
echo $document->saveHtml(), "\n";
var_dump($document->title, $document->body->tagName, $document->head->childElementCount);
var_dump(get_class($document->body), $document->characterSet);

// Selectors.
var_dump($document->querySelector('ul > li.b')->textContent);
var_dump(count($document->querySelectorAll('li')));
$paragraph = $document->getElementById('first');
var_dump($paragraph->matches('p.a'), $paragraph->closest('body')->tagName);
var_dump($document->querySelector('circle')->namespaceURI);
try {
    $document->querySelector('p[');
} catch (DOMException $exception) {
    var_dump($exception->getMessage());
}

// classList.
$list = $paragraph->classList;
$list->add('c', 'd');
$list->remove('a');
var_dump($list->toggle('b'), $list->contains('c'), $list->length, $list->value);
$list->replace('c', 'e');
foreach ($list as $index => $token) {
    echo "$index: $token\n";
}
var_dump($paragraph->className, $list[0], $list[10]);
try {
    $list->add('has space');
} catch (DOMException $exception) {
    var_dump($exception->getMessage());
}

// innerHTML, outerHTML, insertAdjacentHTML.
$paragraph->innerHTML = '<i>new</i> &amp; <br>';
echo $paragraph->outerHTML, "\n";
$paragraph->insertAdjacentHTML(Dom\AdjacentPosition::BeforeBegin, '<hr>');
$paragraph->insertAdjacentHTML(Dom\AdjacentPosition::AfterEnd, '<span>after</span>');
echo $document->body->innerHTML, "\n";
$paragraph->outerHTML = '<div>replaced</div>';
echo $document->body->innerHTML, "\n";

// Collections.
$items = $document->getElementsByTagName('li');
var_dump($items->length, $items[1]->textContent, $items['nope']);
var_dump($document->getElementsByClassName('b')->length);
var_dump($document->body->children->length);

// Attributes on HTML elements are lowercased.
$document->body->setAttribute('DATA-X', '1');
var_dump($document->body->getAttribute('data-x'), $document->body->hasAttribute('DATA-X'));
echo $document->saveXml($document->body->firstElementChild), "\n";
