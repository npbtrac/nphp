<?php
// Reading SimpleXML: properties, attributes, iteration, casts, the
// properties var_dump() and friends show, namespaces and XPath.
function t($label, $callback) {
    try {
        $result = $callback();
        echo $label, ': ';
        var_dump($result);
    } catch (Throwable $e) {
        echo $label, ': ', get_class($e), ': ', $e->getMessage(), "\n";
    }
}

$xml = <<<'XML'
<?xml version="1.0" encoding="UTF-8"?>
<library xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns="urn:books" id="lib" open="0">
  <book id="1" lang="en">
    <title>PHP Internals</title>
    <dc:creator>Ann</dc:creator>
    <price currency="EUR">12.50</price>
    <tags><tag>php</tag><tag>c</tag></tags>
  </book>
  <book id="2">
    <title>Rust &amp; You</title>
    <dc:creator>Bob</dc:creator>
    <price>7</price>
    <empty/>
    <zero>0</zero>
  </book>
  <!-- a comment -->
  <note>Mixed <b>bold</b> text</note>
</library>
XML;

$lib = simplexml_load_string($xml);
var_dump($lib);
print_r($lib);
echo "\n";
var_export($lib->book[1]);
echo "\n";
echo json_encode($lib), "\n";
echo json_encode($lib->book[0]->tags), "\n";
var_dump((array) $lib->book[0]);
var_dump(get_object_vars($lib->book[1]));
var_dump((array) $lib->book);

t('name', fn() => [$lib->getName(), $lib->book->getName(), $lib->book[1]->title->getName()]);
t('strings', fn() => [(string) $lib->book->title, (string) $lib->book[1]->title, (string) $lib['id'], (string) $lib->book[0]['lang'], (string) $lib->note, (string) $lib->missing]);
t('echo', function () use ($lib) { echo $lib->book->price, '|', $lib->book[1]->price, '|', "{$lib->book->title}", "\n"; return null; });
t('numbers', fn() => [(int) $lib->book->price, (float) $lib->book->price, $lib->book->price + 1, $lib->book[1]->price * 2, $lib->book[1]->price % 4, $lib->book[1]->price | 8, intval($lib->book[1]->price), floatval($lib->book->price)]);
t('bools', fn() => [(bool) $lib->book, (bool) $lib->missing, (bool) $lib->book[1]->empty, (bool) $lib->book[1]->zero, (bool) $lib->book[1]->empty[0], (bool) $lib['open'], (bool) $lib->children(), (bool) $lib->attributes(), (bool) simplexml_load_string('<r/>')]);
t('if', function () use ($lib) { $out = []; foreach (['book', 'missing', 'note'] as $name) { $out[] = $lib->$name ? 'yes' : 'no'; } return $out; });
t('compare', fn() => [$lib->book->price == 12.5, $lib->book[1]->price == 7, $lib->book[1]->price === '7', $lib->book->title == 'PHP Internals', $lib->book[1]->zero == false, $lib->book[1]->empty == false, $lib->book[1]->price > 5, $lib->book[1]->price <=> 8]);
t('identity', fn() => [$lib->book == $lib->book, $lib->book[0] == $lib->book[0], $lib->book[0] == $lib->book[1], $lib == $lib->book[0], $lib->book[0]->title == $lib->book[0]->title, $lib->book[0] === $lib->book[0]]);
t('count', fn() => [count($lib), count($lib->book), count($lib->book[0]), count($lib->book[0]->tags->tag), count($lib->missing), $lib->book->count(), count($lib->book[0]->attributes()), count($lib->children('http://purl.org/dc/elements/1.1/'))]);
t('isset', fn() => [isset($lib->book), isset($lib->missing), isset($lib->book[1]), isset($lib->book[2]), isset($lib['id']), isset($lib['nope']), isset($lib->book[0]['lang']), isset($lib->book[1]['lang']), isset($lib->book->title), isset($lib->missing->deeper)]);
t('empty', fn() => [empty($lib->book), empty($lib->missing), empty($lib->book[1]->empty), empty($lib->book[1]->zero), empty($lib->book[1]->price), empty($lib['open']), empty($lib['id']), empty($lib->book[0]->tags)]);
t('coalesce', fn() => [$lib->missing ?? 'default', (string) ($lib->book->title ?? 'x'), $lib['nope'] ?? 'no-attr', (string) ($lib['id'] ?? 'x'), $lib->missing->deeper ?? 'deep']);
t('offsets', fn() => [(string) $lib->book[0]->title, (string) $lib->book[1]->title, $lib->book[2], $lib->book[-1], (string) $lib->book[0][0]->title, $lib->book[0][1]]);

echo "== foreach children ==\n";
foreach ($lib->book as $key => $book) {
    echo $key, ': ', $book['id'], ' ', $book->title, "\n";
    foreach ($book->children() as $childKey => $child) {
        echo "  ", $childKey, ' = ', trim((string) $child), "\n";
    }
    foreach ($book->attributes() as $attributeKey => $attribute) {
        echo "  @", $attributeKey, ' = ', $attribute, "\n";
    }
}
foreach ($lib->book[0]->tags->tag as $tag) {
    echo "tag ", $tag, "\n";
}
foreach ($lib->missing as $nothing) {
    echo "never\n";
}
var_dump(iterator_to_array($lib->book[0]->tags->tag, false));
var_dump(iterator_to_array($lib->children(), true));

echo "== namespaces ==\n";
var_dump($lib->getNamespaces(), $lib->getNamespaces(true), $lib->getDocNamespaces(), $lib->getDocNamespaces(true), $lib->book->getDocNamespaces(true, false));
$dc = $lib->book[0]->children('http://purl.org/dc/elements/1.1/');
var_dump($dc->creator, (string) $dc->creator);
var_dump((string) $lib->book[1]->children('dc', true)->creator);
var_dump($lib->book[0]->children('dc', true));
$ns = simplexml_load_string('<r xmlns:x="urn:x"><x:a x:attr="v" plain="p">one</x:a><a>two</a></r>');
var_dump($ns->a, $ns->children('urn:x')->a, $ns->children('x', true)->a->attributes('x', true), $ns->children('x', true)->a->attributes());
var_dump($ns->children('urn:x')->a->attributes('urn:x')['attr']);
$prefixed = simplexml_load_string('<r xmlns:x="urn:x"><x:a>one</x:a><a>two</a></r>', 'SimpleXMLElement', 0, 'x', true);
var_dump($prefixed->a, (string) $prefixed->a);
$byUri = new SimpleXMLElement('<r xmlns:x="urn:x"><x:a>one</x:a><a>two</a></r>', 0, false, 'urn:x');
var_dump((string) $byUri->a, $byUri->getNamespaces(true));

echo "== xpath ==\n";
$lib->registerXPathNamespace('b', 'urn:books');
foreach ($lib->xpath('//b:book/b:title') as $title) {
    echo $title, "\n";
}
var_dump($lib->xpath('//dc:creator'));
var_dump($lib->xpath('//b:book/@id'));
var_dump($lib->xpath('//b:title/text()'));
var_dump($lib->xpath('//comment()'));
var_dump($lib->xpath('count(//b:book)'));
var_dump($lib->xpath('//nothing'));
var_dump($lib->book[0]->xpath('*[1]'));
var_dump($lib->book[0]->attributes()->xpath('.'));
var_dump($lib->xpath('///bad['));
$plain = simplexml_load_string('<a><b><c>1</c><c>2</c></b><b><c>3</c></b></a>');
var_dump($plain->xpath('/a/b/c[2]'), $plain->xpath('//c[. > 1]'), $plain->b[1]->xpath('..'));

echo "== misc ==\n";
t('class', fn() => [get_class(simplexml_load_string('<a/>', 'SimpleXMLIterator')), get_class(simplexml_load_string('<a><b/></a>', 'SimpleXMLIterator')->b)]);
class MyElement extends SimpleXMLElement {
    public function sayTitle(): string { return 'Title: ' . $this->title; }
}
$mine = simplexml_load_string('<book><title>Hi</title><child><title>Inner</title></child></book>', MyElement::class);
t('subclass', fn() => [get_class($mine), get_class($mine->child), $mine->sayTitle(), $mine->child->sayTitle(), $mine instanceof SimpleXMLElement]);
t('badclass', fn() => simplexml_load_string('<a/>', 'stdClass'));
t('noclass', fn() => simplexml_load_string('<a/>', 'NoSuchClass'));
t('nullclass', fn() => get_class(simplexml_load_string('<a/>', null)));
t('options', fn() => (string) simplexml_load_string('<a><![CDATA[cdata text]]></a>', 'SimpleXMLElement', LIBXML_NOCDATA));
t('cdata', fn() => [(string) simplexml_load_string('<a><![CDATA[cdata text]]></a>'), simplexml_load_string('<a><![CDATA[cdata text]]></a>')]);
t('entities', fn() => (string) simplexml_load_string('<!DOCTYPE a [<!ENTITY e "entity">]><a>&e; &lt; &#65;</a>'));
t('entities-noent', fn() => (string) simplexml_load_string('<!DOCTYPE a [<!ENTITY e "entity">]><a>&e;</a>', 'SimpleXMLElement', LIBXML_NOENT));
t('pi', fn() => simplexml_load_string('<a><?target data?><b/></a>'));
t('text-only', fn() => [simplexml_load_string('<a>just text</a>'), simplexml_load_string('<a>  </a>'), simplexml_load_string('<a></a>')]);
t('whitespace', fn() => simplexml_load_string("<a>\n  <b>1</b>\n  <b>2</b>\n</a>"));
t('mixed', fn() => simplexml_load_string('<a>x<b>1</b>y<b>2</b>z</a>'));
t('same-name', fn() => simplexml_load_string('<a><b>1</b><c>2</c><b>3</b></a>'));
t('asxml', fn() => [$lib->book[1]->title->asXML(), $lib->book[0]->tags->asXML(), simplexml_load_string('<a><b x="1"/></a>')->asXML(), $lib->book[0]['lang']->asXML(), $lib->missing->asXML()]);
t('savexml', fn() => simplexml_load_string('<?xml version="1.0" encoding="ISO-8859-1"?><a>é</a>')->saveXML());
t('tostring-methods', fn() => [$lib->book[0]->title->__toString(), strlen($lib->book->title), str_repeat($lib->book[1]->price, 2), strtoupper($lib->book->title), in_array('7', [$lib->book[1]->price]), array_map('strval', iterator_to_array($lib->book[0]->tags->tag, false))]);
t('sort', function () use ($lib) { $prices = [$lib->book[0]->price, $lib->book[1]->price]; sort($prices); return array_map('strval', $prices); });
t('serialize', fn() => serialize($lib));
t('unserialize', fn() => unserialize('O:16:"SimpleXMLElement":0:{}'));
t('clone', function () use ($lib) { $copy = clone $lib; $copy->book[0]->title = 'Changed'; return [(string) $lib->book[0]->title, (string) $copy->book[0]->title, $copy == $lib]; });
t('clone-child', function () use ($lib) { $copy = clone $lib->book[1]; $copy->title = 'Copy'; return [(string) $lib->book[1]->title, (string) $copy->title, $copy->asXML()]; });
t('settype', function () use ($lib) { $value = $lib->book[1]; settype($value, 'array'); return $value; });

echo "== iterator ==\n";
$it = new SimpleXMLIterator('<a><b><c>1</c><c>2</c></b><d>x</d><e><f><g>deep</g></f></e></a>');
for ($it->rewind(); $it->valid(); $it->next()) {
    var_dump($it->key(), $it->hasChildren(), (string) $it->current());
    if ($it->hasChildren()) {
        var_dump(get_class($it->getChildren()));
    }
}
foreach (new RecursiveIteratorIterator($it, RecursiveIteratorIterator::SELF_FIRST) as $key => $value) {
    echo str_repeat(' ', 0), $key, ' => ', trim((string) $value), "\n";
}
t('current-after', fn() => $it->current());
t('key-after', fn() => $it->key());
t('valid-after', fn() => $it->valid());
$attrIt = simplexml_load_string('<a x="1" y="2"/>', 'SimpleXMLIterator')->attributes();
foreach ($attrIt as $name => $value) {
    echo $name, '=', $value, ' ', var_export($attrIt->hasChildren(), true), "\n";
}

