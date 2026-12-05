<?php
// Writing through SimpleXML: properties and attributes set, created,
// appended and unset, addChild()/addAttribute(), nested writes,
// compound assignments, and the errors and warnings of each.
function t($label, $callback) {
    try {
        $result = $callback();
        echo $label, ': ';
        var_dump($result);
    } catch (Throwable $e) {
        echo $label, ': ', get_class($e), ': ', $e->getMessage(), "\n";
    }
}
function show($label, SimpleXMLElement $xml) {
    echo $label, ': ', trim(preg_replace('/^<\?xml[^>]*>\s*/', '', $xml->asXML())), "\n";
}

$x = simplexml_load_string('<r a="1"><item>one</item><item>two</item><single>s</single></r>');
$x->single = 'changed';
show('set', $x);
$x->newone = 'created';
show('create', $x);
$x->item[1] = 'TWO';
show('offset set', $x);
$x->item[] = 'three';
show('append', $x);
$x->item[4] = 'five';
show('append past end', $x);
$x->item[-1] = 'negative';
show('negative', $x);
$x['a'] = 'A';
$x['b'] = 'new attribute';
$x['b'] = 2;
show('attributes', $x);
$x->single['lang'] = 'en';
$x->item[0]['n'] = 'zero';
show('child attributes', $x);
$x->fresh['made'] = 'yes';
show('attribute on missing', $x);
$x->deep->deeper->deepest = 'down';
show('nested create', $x);
$x->deep->deeper['k'] = 'v';
$x->deep->deeper->deepest[] = 'again';
show('nested append', $x);
$x->listing[]->entry = 'first';
$x->listing[]->entry = 'second';
show('append chain', $x);
$x->single .= ' more';
$x->counter = 5;
$x->counter += 2;
$x->counter++;
++$x->counter;
$x->counter *= 3;
show('compound', $x);
var_dump($x->brandnew .= 'x', $x->other += 5);
show('compound on missing', $x);
$x->escaped = 'a < b & "c"';
$x['q'] = 'x & y <z>';
show('escaping', $x);
$x->number = 1.5;
$x->flag = true;
$x->nothing = null;
$x->off = false;
show('scalars', $x);
$x->copy = $x->single;
show('copy element', $x);

echo "== unset ==\n";
$u = simplexml_load_string('<r a="1" b="2"><i>1</i><i>2</i><i>3</i><j/><k>x</k></r>');
unset($u->i[1]);
show('unset offset', $u);
unset($u['a']);
show('unset attribute', $u);
unset($u->j);
show('unset element', $u);
unset($u->i);
show('unset all of a name', $u);
unset($u->missing, $u['missing'], $u->missing[3], $u->k->nothing);
show('unset missing', $u);
$attrs = $u->attributes();
unset($attrs['b']);
show('unset via attributes()', $u);
$kids = simplexml_load_string('<r><a/><b/><c/></r>');
$list = $kids->children();
unset($list[1]);
show('unset via children()', $kids);

echo "== add ==\n";
$a = new SimpleXMLElement('<root xmlns:p="urn:p"/>');
// A bare '&' in addChild()'s value is an unterminated entity; whether
// libxml2 warns about it depends on its version, so the main tree avoids it.
$child = $a->addChild('child', 'text and more');
$child->addAttribute('id', '7');
$child->addChild('grand');
$ns = $a->addChild('p:named', 'in p', 'urn:p');
$ns->addAttribute('p:flag', 'yes', 'urn:p');
$a->addChild('other:thing', null, 'urn:other');
$a->addChild('plain', 'no ns', '');
$a->addChild('noval');
show('added', $a);
var_dump($ns->getName(), $ns->getNamespaces(), $a->getDocNamespaces(true));
t('addChild empty', fn() => $a->addChild(''));
t('addAttribute empty', fn() => $a->addAttribute('', 'v'));
t('addAttribute exists', fn() => $child->addAttribute('id', '8'));
t('addAttribute ns no prefix', fn() => $a->addAttribute('plain', 'v', 'urn:x'));
t('addChild to attributes', fn() => $a->attributes()->addChild('nope'));
t('addChild to missing', fn() => $a->missing->addChild('nope'));
t('addAttribute on attribute', function () use ($child) { $child['id']->addAttribute('extra', '1'); return $child->asXML(); });
t('addChild entity', fn() => $a->addChild('ent', 'a &amp; b')->asXML());
t('addChild bad entity', fn() => @(new SimpleXMLElement('<scratch/>'))->addChild('bad', 'a & b') instanceof SimpleXMLElement);

echo "== errors ==\n";
$e = simplexml_load_string('<r a="1"><d>1</d><d>2</d></r>');
t('empty element name', function () use ($e) { $e->{''} = 'x'; });
t('empty attribute name', function () use ($e) { $e[''] = 'x'; });
t('trimmed attribute name', function () use ($e) { $e[' 7 '] = 'x'; return $e->asXML(); });
t('float attribute name', function () use ($e) { $e[1.5] = 'x'; return $e->asXML(); });
t('array value', function () use ($e) { $e->v = [1]; });
t('object value', function () use ($e) { $e->v = new stdClass; });
t('array attribute', function () use ($e) { $e['v'] = [1]; });
t('subclass value', function () use ($e) { $e->v = simplexml_load_string('<x>it</x>', 'SimpleXMLIterator'); });
t('element value', function () use ($e) { $e->v = simplexml_load_string('<x>copied</x>'); return (string) $e->v; });
t('duplicate assign', function () use ($e) { $e->d = 'x'; return $e->asXML(); });
t('append to attributes', function () use ($e) { $list = $e->attributes(); $list[] = 'x'; });
t('append to root', function () use ($e) { $e[] = 'x'; });
t('unnamed attribute', function () use ($e) { $e[]->x = 'y'; });
t('attribute number', function () use ($e) { $list = $e->attributes(); $list[3] = 'x'; return $e->asXML(); });
t('attribute number exists', function () use ($e) { $list = $e->attributes(); $list[0] = 'changed'; return $e->asXML(); });
t('duplicate attribute', function () use ($e) { $e['a'][0] = 'x'; return $e->asXML(); });
t('root offset', function () use ($e) { $e[1] = 'x'; return $e->asXML(); });
t('root offset zero', function () use ($e) { $e[0] = 'zero'; return $e->asXML(); });
t('by reference', function () use ($e) { $ref = &$e->d; });
t('foreach by reference', function () use ($e) { foreach ($e as &$v) {} });
t('increment attribute', function () use ($e) { $e['n'] = 1; $e['n']++; return (string) $e['n']; });
t('concat attribute', function () use ($e) { $e['a'] .= 'x'; return (string) $e['a']; });

echo "== live objects ==\n";
$l = simplexml_load_string('<r><a>1</a><b>2</b></r>');
$keepA = $l->a;
$keepB = $l->b[0];
unset($l->a);
var_dump((string) $keepA, $keepA->getName(), $keepA->asXML());
$keepA->inner = 'still works';
var_dump($keepA->asXML());
show('after unset', $l);
$l->b = 'replaced';
var_dump((string) $keepB);
$text = $l->b;
$l->b = 'again';
var_dump((string) $text);
$it = simplexml_load_string('<r><i>1</i><i>2</i><i>3</i><i>4</i></r>');
foreach ($it->i as $item) {
    echo 'visit ', $item, "\n";
    if ((string) $item === '2') {
        unset($it->i[0]);
    }
}
show('unset while iterating', $it);
foreach ($it->i as $item) {
    unset($it->i[0]);
    echo 'gone ', $item, "\n";
}
show('unset current while iterating', $it);

echo "== files ==\n";
$path = tempnam(sys_get_temp_dir(), 'sxe');
$doc = simplexml_load_string('<?xml version="1.0"?><root><child a="1">text</child></root>');
var_dump($doc->asXML($path), file_get_contents($path));
var_dump($doc->child->asXML($path), file_get_contents($path));
$loaded = simplexml_load_file($path);
print_r($loaded);
$fromUrl = new SimpleXMLElement($path, 0, true);
var_dump($fromUrl->getName());
unlink($path);
t('missing file', fn() => @simplexml_load_file($path));
t('nul filename', fn() => simplexml_load_file("a\0b"));
t('nul asXML', fn() => $doc->asXML("a\0b"));
