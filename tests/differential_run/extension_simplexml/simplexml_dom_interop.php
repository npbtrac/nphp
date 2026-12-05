<?php
// simplexml_import_dom() and dom_import_simplexml() share one document:
// changes made through either side show on the other, and nodes stay
// alive while either side refers to them.
function t($label, $callback) {
    try {
        $result = $callback();
        echo $label, ': ';
        var_dump($result);
    } catch (Throwable $e) {
        echo $label, ': ', get_class($e), ': ', $e->getMessage(), "\n";
    }
}

$dom = new DOMDocument();
$dom->loadXML('<root><item id="1">one</item><item id="2">two</item></root>');
$sxe = simplexml_import_dom($dom);
var_dump($sxe->getName(), (string) $sxe->item[1], (string) $sxe->item[0]['id']);
$sxe->item[0] = 'ONE';
$sxe->addChild('added', 'by simplexml');
echo $dom->saveXML();
$dom->documentElement->appendChild($dom->createElement('fromdom', 'by dom'));
var_dump((string) $sxe->fromdom, count($sxe->children()));

$element = dom_import_simplexml($sxe->item[1]);
var_dump(get_class($element), $element->textContent, $element->getAttribute('id'));
$element->setAttribute('id', 'changed');
var_dump((string) $sxe->item[1]['id']);
var_dump($element === dom_import_simplexml($sxe->item[1]), $element->ownerDocument === $dom, $element->parentNode === $dom->documentElement);
$attribute = dom_import_simplexml($sxe->item[0]['id']);
var_dump(get_class($attribute), $attribute->value);
$rootElement = dom_import_simplexml($sxe);
var_dump($rootElement === $dom->documentElement);

echo "== import elements ==\n";
$fromElement = simplexml_import_dom($dom->documentElement->firstChild);
var_dump($fromElement->getName(), (string) $fromElement);
$sub = simplexml_import_dom($dom->getElementsByTagName('fromdom')->item(0), 'SimpleXMLIterator');
var_dump(get_class($sub), (string) $sub);
class Mine extends SimpleXMLElement {}
var_dump(get_class(simplexml_import_dom($dom, Mine::class)));
t('import text', fn() => simplexml_import_dom($dom->documentElement->firstChild->firstChild));
t('import stdClass', fn() => simplexml_import_dom(new stdClass));
t('import detached', fn() => simplexml_import_dom(new DOMElement('lonely')));
t('import no root', fn() => simplexml_import_dom(new DOMDocument()));
t('import bad class', fn() => simplexml_import_dom($dom, 'DOMDocument'));
t('dom import stdClass', fn() => dom_import_simplexml(new stdClass));
t('dom import attribute list', fn() => get_class(dom_import_simplexml($sxe->attributes())));
t('dom import missing', fn() => dom_import_simplexml($sxe->nothing));
t('dom import uninitialized', fn() => dom_import_simplexml((new ReflectionClass('SimpleXMLElement'))->newInstanceWithoutConstructor()));

echo "== lifetimes ==\n";
// The DOM document goes away first: SimpleXML keeps it.
function make_sxe() {
    $document = new DOMDocument();
    $document->loadXML('<a><b>kept</b></a>');
    return simplexml_import_dom($document);
}
$kept = make_sxe();
var_dump((string) $kept->b, $kept->asXML());
$back = dom_import_simplexml($kept->b);
var_dump($back->ownerDocument->saveXML());
unset($kept);
var_dump($back->textContent, $back->ownerDocument->documentElement->nodeName);

// SimpleXML goes away first: DOM keeps the document.
$s = simplexml_load_string('<x><y>first</y><z/></x>');
$y = dom_import_simplexml($s->y);
unset($s);
var_dump($y->textContent, $y->ownerDocument->saveXML());

// DOM removes a node SimpleXML still holds.
$d = new DOMDocument();
$d->loadXML('<list><entry>a</entry><entry>b</entry></list>');
$s = simplexml_import_dom($d);
$held = $s->entry[0];
$d->documentElement->removeChild($d->documentElement->firstChild);
var_dump((string) $held, $held->getName(), $held->asXML(), count($s->entry));
$held->note = 'detached but alive';
var_dump($held->asXML());
unset($d);
var_dump((string) $s->entry, $s->asXML());

// SimpleXML removes a node DOM still holds.
$d = new DOMDocument();
$d->loadXML('<list><entry>a</entry><entry>b</entry></list>');
$s = simplexml_import_dom($d);
$entry = $d->getElementsByTagName('entry')->item(1);
unset($s->entry[1]);
var_dump($entry->textContent, $entry->parentNode, $d->saveXML());
$entry->appendChild($d->createTextNode('!'));
var_dump($entry->textContent);
unset($s->entry);
var_dump($d->saveXML());

// Replacing the DOM's content under SimpleXML.
$d = new DOMDocument();
$d->loadXML('<r><old>1</old></r>');
$s = simplexml_import_dom($d);
$old = $s->old;
$d->documentElement->textContent = 'replaced';
var_dump((string) $old, $old->asXML(), (string) $s);
$d->loadXML('<other/>');
var_dump($s->getName(), $s->asXML(), $d->documentElement->nodeName);

// Many objects on one node, from both sides.
$d = new DOMDocument();
$d->loadXML('<r><n>v</n></r>');
$s = simplexml_import_dom($d);
$items = [];
for ($i = 0; $i < 5; $i++) {
    $items[] = $s->n;
    $items[] = dom_import_simplexml($s->n);
}
$d->documentElement->removeChild($d->documentElement->firstChild);
unset($s, $d);
foreach ($items as $item) {
    echo get_class($item), ' ', $item instanceof DOMNode ? $item->textContent : (string) $item, "\n";
}
unset($items);
echo "done\n";
