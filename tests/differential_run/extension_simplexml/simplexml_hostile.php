<?php
// Hostile input must never crash: malformed and huge documents, deep
// trees, nodes freed under live objects, XPath errors, objects that were
// never set up.
//
// libxml2's own messages, and whether it reports one at all (an empty
// document, for example), differ between libxml2 versions: CI's PHP links
// an older one than nphp bundles. So they are kept internal and dropped.
libxml_use_internal_errors(true);

function t($label, $callback) {
    try {
        $result = $callback();
        echo $label, ': ';
        var_dump($result);
    } catch (Throwable $e) {
        echo $label, ': ', get_class($e), ': ', $e->getMessage(), "\n";
    }
    libxml_clear_errors();
}

echo "== malformed ==\n";
t('empty string', fn() => simplexml_load_string(''));
t('garbage', fn() => simplexml_load_string('<a><b></a>'));
t('not xml', fn() => simplexml_load_string('just text'));
t('constructor', fn() => new SimpleXMLElement('<broken'));
t('constructor empty', fn() => new SimpleXMLElement(''));
t('quiet garbage', fn() => simplexml_load_string('<a><b></a>'));
t('recover', fn() => simplexml_load_string('<a><b>text</a>', 'SimpleXMLElement', LIBXML_RECOVER)?->asXML());
t('options too large', fn() => simplexml_load_string('<a/>', 'SimpleXMLElement', PHP_INT_MAX));
t('constructor options', fn() => new SimpleXMLElement('<a/>', PHP_INT_MAX));
t('nul in data', fn() => simplexml_load_string("<a>x\0y</a>"));
t('nul in names', function () {
    $x = simplexml_load_string('<a><b>1</b></a>');
    $x->{"b\0c"} = 'nul';
    $x["at\0tr"] = 'v';
    return [$x->asXML(), (string) $x->{"b\0zzz"}, isset($x["at\0other"])];
});
t('nul xpath', fn() => simplexml_load_string('<a><b/></a>')->xpath("//b\0junk"));

echo "== xpath errors ==\n";
$x = simplexml_load_string('<a><b>1</b></a>');
t('invalid', fn() => $x->xpath('//b['));
t('unknown function', fn() => @$x->xpath('foo()'));
t('number', fn() => $x->xpath('1 + 1'));
t('string', fn() => $x->xpath('string(//b)'));
t('boolean', fn() => $x->xpath('true()'));
t('empty', fn() => $x->xpath(''));
t('namespace', fn() => [$x->registerXPathNamespace('p', 'urn:p'), $x->xpath('//p:b')]);
t('register empty', fn() => $x->registerXPathNamespace('', ''));

echo "== uninitialized ==\n";
$blank = (new ReflectionClass('SimpleXMLElement'))->newInstanceWithoutConstructor();
t('property', fn() => $blank->a);
t('write', function () use ($blank) { $blank->a = 1; });
t('dimension', fn() => $blank['a']);
t('isset', fn() => isset($blank->a));
t('unset', function () use ($blank) { unset($blank->a); });
t('string', fn() => (string) $blank);
t('int', fn() => (int) $blank);
t('count', fn() => count($blank));
t('foreach', function () use ($blank) { foreach ($blank as $item) {} });
t('asXML', fn() => $blank->asXML());
t('xpath', fn() => $blank->xpath('/'));
t('register', fn() => $blank->registerXPathNamespace('a', 'b'));
t('children', fn() => $blank->children());
t('attributes', fn() => $blank->attributes());
t('getName', fn() => $blank->getName());
t('getNamespaces', fn() => $blank->getNamespaces());
t('getDocNamespaces', fn() => $blank->getDocNamespaces());
t('array', fn() => (array) $blank);
t('compare', fn() => [$blank == $blank, $blank == (new ReflectionClass('SimpleXMLElement'))->newInstanceWithoutConstructor()]);
t('clone', fn() => get_class(clone $blank));
t('json', fn() => json_encode($blank));
$reused = new SimpleXMLElement('<first><a>1</a></first>');
$reused->__construct('<second><b>2</b></second>');
t('constructed twice', fn() => $reused->asXML());

echo "== freed under live objects ==\n";
$doc = simplexml_load_string('<r><a><b><c>deep</c></b></a><d/></r>');
$c = $doc->a->b->c;
$b = $doc->a->b;
unset($doc->a);
var_dump((string) $c, $c->asXML(), $b->asXML(), $doc->asXML());
$c->more = 'added to a detached node';
$b->c[1] = 'second';
var_dump($b->asXML());
unset($doc);
var_dump((string) $c, $b->getName(), (string) $b->c[1]);
unset($b);
var_dump((string) $c);
$list = simplexml_load_string('<r><i a="1">1</i><i>2</i></r>');
$attr = $list->i[0]['a'];
$first = $list->i[0];
unset($list->i[0]['a']);
var_dump((string) $attr, $attr->getName());
unset($list->i[0]);
unset($list->i);
var_dump((string) $first, (string) $attr, $list->asXML());
$list->i = 'new';
var_dump($list->asXML());
$text = simplexml_load_string('<r><t>a</t></r>');
$t = $text->t;
$text->t = 'replacement';
$text->t = 'again';
var_dump((string) $t);
$iter = simplexml_load_string('<r><i>1</i><i>2</i><i>3</i></r>');
foreach ($iter->i as $item) {
    unset($iter->i);
    echo 'visited ', $item, "\n";
}
var_dump($iter->asXML());
$kids = simplexml_load_string('<r><a/><b/></r>')->children();
foreach ($kids as $name => $kid) {
    unset($kids[0]);
    echo $name, "\n";
}
$attrs = simplexml_load_string('<r a="1" b="2" c="3"/>')->attributes();
foreach ($attrs as $name => $value) {
    unset($attrs[$name]);
    echo $name, '=', $value, "\n";
}
var_dump($attrs->asXML());

echo "== deep and wide ==\n";
$depth = 2000;
$deep = simplexml_load_string(str_repeat('<n>', $depth) . 'bottom' . str_repeat('</n>', $depth), 'SimpleXMLElement', LIBXML_PARSEHUGE);
var_dump($deep !== false);
if ($deep) {
    $node = $deep;
    for ($level = 1; $level < $depth; $level++) {
        $node = $node->n;
    }
    var_dump((string) $node);
    var_dump(strlen($deep->asXML()), count($deep->getNamespaces(true)), count($deep->getDocNamespaces(true)));
    var_dump(count($deep->xpath('//n')));
    $copy = clone $deep;
    var_dump(strlen($copy->asXML()));
    unset($deep->n);
    var_dump($deep->asXML());
}
$tooDeep = @simplexml_load_string(str_repeat('<n>', 100000) . str_repeat('</n>', 100000));
var_dump($tooDeep === false);
$wide = simplexml_load_string('<r>' . str_repeat('<i>x</i>', 20000) . '</r>');
var_dump(count($wide->i), count((array) $wide), count($wide->xpath('/r/i')), strlen(json_encode($wide)));
$sum = 0;
foreach ($wide->i as $item) {
    $sum += strlen($item);
}
var_dump($sum);
unset($wide->i);
var_dump($wide->asXML());
$big = simplexml_load_string('<r>' . str_repeat('y', 1000000) . '</r>');
var_dump(strlen((string) $big), strlen($big->asXML()));
$bomb = '<?xml version="1.0"?><!DOCTYPE lolz [<!ENTITY lol "lol"><!ENTITY lol1 "&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;"><!ENTITY lol2 "&lol1;&lol1;&lol1;&lol1;&lol1;&lol1;&lol1;&lol1;&lol1;&lol1;"><!ENTITY lol3 "&lol2;&lol2;&lol2;&lol2;&lol2;&lol2;&lol2;&lol2;&lol2;&lol2;">]><lolz>&lol3;</lolz>';
// Whether libxml2 loads this document at all (CI's older one refuses it),
// and whether reading its text expands the entity references, depend on
// the libxml2 version. Either outcome is accepted; when it loads with
// LIBXML_NOENT, the text must be the 3,000 expanded bytes.
t('entities', function () use ($bomb) {
    $loaded = simplexml_load_string($bomb);
    return $loaded === false || $loaded instanceof SimpleXMLElement;
});
t('entities substituted', function () use ($bomb) {
    $loaded = simplexml_load_string($bomb, 'SimpleXMLElement', LIBXML_NOENT);
    return $loaded === false || strlen((string) $loaded) === 3000;
});
t('entity dump', fn() => is_array((array) simplexml_load_string($bomb)));

echo "== cycles ==\n";
$owner = simplexml_load_string('<r><a/></r>');
$holder = new stdClass;
$holder->self = $holder;
$holder->xml = $owner->a;
unset($holder, $owner);
var_dump(gc_collect_cycles() >= 0);
class Node extends SimpleXMLElement {}
$typed = simplexml_load_string('<r><c>1</c></r>', Node::class);
$keepIterating = $typed->c;
foreach ($keepIterating as $value) {
    $GLOBALS['leaked'] = $value;
}
unset($typed, $keepIterating);
var_dump((string) $leaked, get_class($leaked));
echo "done\n";
