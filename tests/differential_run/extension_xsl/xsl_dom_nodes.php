<?php
// XSLTProcessor with DOM objects: transformToDoc() and its result class,
// nodes handed to and returned by PHP functions, keys, and documents
// changed by PHP code during a transformation, compared with PHP.

$stylesheet = new DOMDocument;
$stylesheet->loadXML(<<<'XSL'
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:php="http://php.net/xsl">
  <xsl:key name="by-kind" match="item" use="@kind"/>
  <xsl:template match="/">
    <result>
      <count><xsl:value-of select="php:function('countNodes', //item)"/></count>
      <fruit><xsl:value-of select="count(key('by-kind', 'fruit'))"/></fruit>
      <made><xsl:copy-of select="php:function('makeNode', string(//item[1]))"/></made>
      <xsl:for-each select="//item">
        <name><xsl:value-of select="php:function('describeNode', .)"/></name>
      </xsl:for-each>
    </result>
  </xsl:template>
</xsl:stylesheet>
XSL);

function countNodes(array $nodeItems): int
{
    foreach ($nodeItems as $node) {
        echo get_class($node), ' ', $node->nodeName, ' ', $node->getAttribute('kind'), "\n";
    }
    return count($nodeItems);
}

function makeNode(string $text): DOMElement
{
    $document = new DOMDocument;
    $element = $document->createElement('made', strtoupper($text));
    $element->setAttribute('by', 'php');
    $document->appendChild($element);
    return $element;
}

function describeNode(array $nodeItems): string
{
    $node = $nodeItems[0];
    return $node->textContent . '@' . $node->parentNode->nodeName . ':' . $node->getNodePath();
}

$document = new DOMDocument;
$document->loadXML('<list><item kind="fruit">apple</item><item kind="tree">oak</item><item kind="fruit">pear</item></list>');

$processor = new XSLTProcessor;
$processor->registerPHPFunctions();
$processor->importStylesheet($stylesheet);
$result = $processor->transformToDoc($document);
echo get_class($result), "\n";
echo $result->saveXML();
var_dump($result->documentElement->firstChild->textContent);

// Result classes that are not DOMDocument ones.
foreach (['NoSuchClass', 'stdClass', 'SimpleXMLElement'] as $className) {
    try {
        $processor->transformToDoc($document, $className);
    } catch (TypeError $error) {
        echo get_class($error), ': ', $error->getMessage(), "\n";
    }
}

// SimpleXML input with a SimpleXML result class.
$simple = simplexml_load_string('<list><item kind="fruit">plum</item></list>');
$plain = new DOMDocument;
$plain->loadXML('<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:template match="/"><out><xsl:for-each select="//item"><v><xsl:value-of select="."/></v></xsl:for-each></out></xsl:template></xsl:stylesheet>');
$plainProcessor = new XSLTProcessor;
$plainProcessor->importStylesheet($plain);
$simpleResult = $plainProcessor->transformToDoc($simple, SimpleXMLElement::class);
echo get_class($simpleResult), ' ', $simpleResult->asXML();
try {
    $plainProcessor->transformToDoc($simple, DOMDocument::class);
} catch (TypeError $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}

// An element as the stylesheet, and as the document.
$plainProcessor->importStylesheet($plain->documentElement);
echo $plainProcessor->transformToXml($document->documentElement->firstChild);

// A PHP function returning something that isn't a node.
$bad = new DOMDocument;
$bad->loadXML('<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:php="http://php.net/xsl"><xsl:template match="/"><xsl:value-of select="php:function(\'makeObject\')"/></xsl:template></xsl:stylesheet>');
function makeObject(): stdClass
{
    return new stdClass;
}
$plainProcessor->registerPHPFunctions('makeObject');
$plainProcessor->importStylesheet($bad);
try {
    $plainProcessor->transformToXml($document);
} catch (TypeError $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}

// A transformation can't import a stylesheet while it runs.
$reentrant = new DOMDocument;
$reentrant->loadXML('<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:php="http://php.net/xsl"><xsl:template match="/"><xsl:value-of select="php:function(\'importAgain\')"/></xsl:template></xsl:stylesheet>');
function importAgain(): string
{
    global $plainProcessor, $plain;
    try {
        $plainProcessor->importStylesheet($plain);
    } catch (Error $error) {
        return $error->getMessage();
    }
    return 'imported';
}
$plainProcessor->registerPHPFunctions('importAgain');
$plainProcessor->importStylesheet($reentrant);
var_dump($plainProcessor->transformToXml($document));

// The input document is the one PHP code changes.
$changer = new DOMDocument;
$changer->loadXML('<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:php="http://php.net/xsl"><xsl:template match="/"><xsl:value-of select="php:function(\'changeNode\', /list)"/></xsl:template></xsl:stylesheet>');
function changeNode(array $nodeItems): string
{
    $nodeItems[0]->setAttribute('changed', 'yes');
    return 'changed';
}
$plainProcessor->registerPHPFunctions('changeNode');
$plainProcessor->importStylesheet($changer);
var_dump($plainProcessor->transformToXml($document));
echo $document->saveXML();
