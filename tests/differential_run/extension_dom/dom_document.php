<?php
// DOMDocument: loading, saving, creating nodes, HTML, validation and
// XInclude, compared with PHP.

$document = new DOMDocument('1.0', 'UTF-8');
var_dump($document->loadXML('<root xmlns:p="urn:p"><item id="a">one</item><p:item>two</p:item></root>'));
echo $document->saveXML();
echo $document->saveXML($document->documentElement->firstChild), "\n";
echo $document->saveXML(null, LIBXML_NOXMLDECL);

// Namespaced creation.
$element = $document->createElementNS('urn:x', 'x:thing', 'value');
var_dump($element->nodeName, $element->namespaceURI, $element->prefix, $element->localName);
$plain = $document->createElementNS(null, 'plain');
var_dump($plain->namespaceURI);
foreach ([['', 'p:bad'], ['urn:y', 'xml:bad'], ['urn:y', '1bad']] as [$uri, $name]) {
    try {
        $document->createElementNS($uri, $name);
    } catch (DOMException $exception) {
        echo get_class($exception), ' ', $exception->getCode(), ' ', $exception->getMessage(), "\n";
    }
}
$attribute = $document->createAttributeNS('urn:a', 'a:attr');
var_dump($attribute->name, $attribute->namespaceURI, $attribute->prefix);
$document->documentElement->append($element);
echo $document->saveXML();
$empty = new DOMDocument;
var_dump($empty->createAttributeNS('urn:a', 'a:attr'));

// Format output and whitespace.
$pretty = new DOMDocument;
$pretty->preserveWhiteSpace = false;
$pretty->loadXML("<a>\n  <b>x</b>\n\n  <c/>\n</a>");
$pretty->formatOutput = true;
echo $pretty->saveXML();
echo $pretty->saveXML(null, LIBXML_NOEMPTYTAG);

// IDs.
$ids = new DOMDocument;
$ids->loadXML('<!DOCTYPE r [<!ATTLIST e id ID #IMPLIED>]><r><e id="first">1</e><e id="second">2</e></r>');
var_dump($ids->getElementById('second')->textContent, $ids->getElementById('none'));

// Import and adopt.
$source = new DOMDocument;
$source->loadXML('<s><t a="1">text<u/></t></s>');
$target = new DOMDocument;
$target->loadXML('<target/>');
$shallow = $target->importNode($source->documentElement->firstChild);
$deep = $target->importNode($source->documentElement->firstChild, true);
$target->documentElement->append($shallow, $deep);
echo $target->saveXML();
$adopted = $target->adoptNode($source->documentElement->firstChild);
var_dump($adopted->ownerDocument === $target, $adopted->parentNode);
$target->documentElement->append($adopted);
echo $target->saveXML(), $source->saveXML();
var_dump($target->importNode($source));

// normalizeDocument.
$texts = new DOMDocument;
$texts->loadXML('<r/>');
$texts->documentElement->append('a', 'b', '', 'c');
var_dump($texts->documentElement->childNodes->length);
$texts->normalizeDocument();
var_dump($texts->documentElement->childNodes->length, $texts->documentElement->textContent);

// registerNodeClass.
class MyElement extends DOMElement
{
    public function describeElement(): string
    {
        return 'element ' . $this->nodeName;
    }
}
$classes = new DOMDocument;
var_dump($classes->registerNodeClass('DOMElement', 'MyElement'));
$classes->loadXML('<root><child/></root>');
echo $classes->documentElement->describeElement(), "\n";
echo get_class($classes->createElement('x')), "\n";
var_dump($classes->registerNodeClass('DOMElement', null));
echo get_class($classes->createElement('y')), "\n";
try {
    $classes->registerNodeClass('DOMNode', 'stdClass');
} catch (Error $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}
try {
    $classes->registerNodeClass('NoSuchClass', null);
} catch (TypeError $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}

// HTML.
$html = new DOMDocument;
var_dump($html->loadHTML('<html><head><title>T</title></head><body><p class="x">Hi<br>there</p></body></html>'));
echo $html->saveHTML();
echo $html->saveHTML($html->getElementsByTagName('p')->item(0)), "\n";
var_dump($html->documentElement->nodeName, $html->doctype->name);
$fragment = new DOMDocument;
$fragment->loadHTML('<p>no wrapper</p>', LIBXML_HTML_NOIMPLIED | LIBXML_HTML_NODEFDTD);
echo $fragment->saveHTML();
libxml_use_internal_errors(true);
$broken = new DOMDocument;
var_dump($broken->loadHTML('<div><span>unclosed</div><bogus>'));
libxml_clear_errors();
libxml_use_internal_errors(false);

// DTD validation.
$invalid = new DOMDocument;
$invalid->loadXML('<!DOCTYPE note [<!ELEMENT note (to)><!ELEMENT to (#PCDATA)>]><note><from>x</from></note>');
var_dump($invalid->validate());

// XML Schema.
$schema = <<<'XSD'
<?xml version="1.0"?>
<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">
  <xs:element name="order">
    <xs:complexType>
      <xs:sequence>
        <xs:element name="quantity" type="xs:positiveInteger"/>
      </xs:sequence>
      <xs:attribute name="id" type="xs:string" use="required"/>
      <xs:attribute name="kind" type="xs:string" default="normal"/>
    </xs:complexType>
  </xs:element>
</xs:schema>
XSD;
$order = new DOMDocument;
$order->loadXML('<order id="1"><quantity>3</quantity></order>');
var_dump($order->schemaValidateSource($schema));
var_dump($order->schemaValidateSource($schema, LIBXML_SCHEMA_CREATE));
echo $order->saveXML();
$badOrder = new DOMDocument;
$badOrder->loadXML('<order><quantity>-3</quantity><extra/></order>');
var_dump($badOrder->schemaValidateSource($schema));
libxml_use_internal_errors(true);
var_dump($badOrder->schemaValidateSource($schema));
foreach (libxml_get_errors() as $error) {
    echo $error->level, ' ', $error->code, ' ', $error->line, ' ', trim($error->message), "\n";
}
libxml_clear_errors();
var_dump($badOrder->schemaValidateSource('<not a schema'));
libxml_clear_errors();
libxml_use_internal_errors(false);
try {
    $order->schemaValidateSource('');
} catch (ValueError $error) {
    echo $error->getMessage(), "\n";
}

// RELAX NG.
$grammar = '<element name="greeting" xmlns="http://relaxng.org/ns/structure/1.0"><text/></element>';
$greeting = new DOMDocument;
$greeting->loadXML('<greeting>hello</greeting>');
var_dump($greeting->relaxNGValidateSource($grammar));
$greeting->loadXML('<farewell/>');
var_dump($greeting->relaxNGValidateSource($grammar));

// XInclude: a missing file falls back.
$include = new DOMDocument;
$include->loadXML('<doc xmlns:xi="http://www.w3.org/2001/XInclude"><xi:include href="missing-file.xml"><xi:fallback><fb/></xi:fallback></xi:include></doc>');
// The message of the missing file depends on libxml2's version.
libxml_use_internal_errors(true);
var_dump($include->xinclude());
libxml_clear_errors();
libxml_use_internal_errors(false);
echo $include->saveXML();

// Saving to a file and loading it back.
$path = tempnam(sys_get_temp_dir(), 'dom');
$document->formatOutput = false;
var_dump($document->save($path) === strlen($document->saveXML()));
$reloaded = new DOMDocument;
var_dump($reloaded->load($path), $reloaded->documentElement->childNodes->length);
var_dump($html->saveHTMLFile($path) > 0);
$reloadedHtml = new DOMDocument;
var_dump($reloadedHtml->loadHTMLFile($path), $reloadedHtml->getElementsByTagName('p')->length);
unlink($path);
