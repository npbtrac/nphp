<?php
// XSLTProcessor: importing a stylesheet, transforming to a string and to
// a file, parameters, EXSLT and the errors libxslt reports, compared with
// PHP.

$stylesheet = new DOMDocument;
$stylesheet->loadXML(<<<'XSL'
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:str="http://exslt.org/strings" xmlns:math="http://exslt.org/math"
    extension-element-prefixes="str math">
  <xsl:output method="xml" indent="yes" encoding="UTF-8"/>
  <xsl:param name="title" select="'default title'"/>
  <xsl:param name="suffix"/>
  <xsl:template match="/catalog">
    <list title="{$title}" count="{count(item)}" max="{math:max(item/@price)}">
      <xsl:for-each select="item">
        <xsl:sort select="@price" data-type="number"/>
        <entry upper="{str:padding(2, '-')}{translate(., 'abc', 'ABC')}{$suffix}">
          <xsl:value-of select="@price"/>
        </entry>
      </xsl:for-each>
    </list>
  </xsl:template>
</xsl:stylesheet>
XSL);

$document = new DOMDocument;
$document->loadXML('<catalog><item price="30">cab</item><item price="5">abc</item><item price="12">bca</item></catalog>');

$processor = new XSLTProcessor;
var_dump($processor->hasExsltSupport());
var_dump($processor->importStylesheet($stylesheet));
echo $processor->transformToXml($document);

// Parameters.
var_dump($processor->setParameter('', 'title', 'Prices'));
var_dump($processor->setParameter('', ['suffix' => '!', 'unused' => 42]));
var_dump($processor->getParameter('', 'title'), $processor->getParameter('', 'unused'), $processor->getParameter('', 'missing'));
echo $processor->transformToXml($document);
var_dump($processor->removeParameter('', 'suffix'), $processor->removeParameter('', 'suffix'));
var_dump($processor->setParameter('urn:ns', 'local', 'v'), $processor->getParameter('urn:ns', 'local'));
foreach ([['urn:ns', '{urn:x}name'], ['urn:ns', 'p:name']] as [$namespace, $name]) {
    try {
        $processor->setParameter($namespace, $name, 'v');
    } catch (ValueError $error) {
        echo get_class($error), ': ', $error->getMessage(), "\n";
    }
}
foreach ([['', 'a', null], ['', ['a' => 'b'], 'c'], ['', [1 => 'b'], null], ["a\0", 'b', 'c']] as [$namespace, $name, $value]) {
    try {
        $processor->setParameter($namespace, $name, $value);
    } catch (Error $error) {
        echo get_class($error), ': ', $error->getMessage(), "\n";
    }
}
$processor->removeParameter('urn:ns', 'local');
$processor->removeParameter('', 'unused');

// Quotes in a parameter value are kept as they are.
$processor->setParameter('', 'title', "it's \"quoted\"");
echo $processor->transformToXml($document);

// Text output, and a document without output.
$text = new DOMDocument;
$text->loadXML('<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:output method="text"/><xsl:template match="/">Items: <xsl:value-of select="count(//item)"/></xsl:template></xsl:stylesheet>');
$textProcessor = new XSLTProcessor;
$textProcessor->importStylesheet($text);
var_dump($textProcessor->transformToXml($document));
$nothing = new DOMDocument;
$nothing->loadXML('<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:output method="text"/><xsl:template match="/"/></xsl:stylesheet>');
$textProcessor->importStylesheet($nothing);
var_dump($textProcessor->transformToXml($document));

// HTML output.
$html = new DOMDocument;
$html->loadXML('<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:output method="html"/><xsl:template match="/"><html><body><p>Count <br/><xsl:value-of select="count(//item)"/></p></body></html></xsl:template></xsl:stylesheet>');
$textProcessor->importStylesheet($html);
echo $textProcessor->transformToXml($document);

// SimpleXML input and stylesheet.
$textProcessor->importStylesheet(simplexml_load_string($text->saveXML()));
var_dump($textProcessor->transformToXml(simplexml_load_string('<catalog><item/><item/></catalog>')));

// To a file.
$outputPath = __DIR__ . '/xsl_transform_output.tmp';
var_dump($textProcessor->transformToUri($document, $outputPath));
var_dump(file_get_contents($outputPath));
unlink($outputPath);

// xsl:message and runtime errors become warnings.
$messages = new DOMDocument;
$messages->loadXML('<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:template match="/"><xsl:message>note this</xsl:message><out/></xsl:template></xsl:stylesheet>');
$textProcessor->importStylesheet($messages);
echo $textProcessor->transformToXml($document);
$terminate = new DOMDocument;
$terminate->loadXML('<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:template match="/"><xsl:message terminate="yes">stop here</xsl:message></xsl:template></xsl:stylesheet>');
$textProcessor->importStylesheet($terminate);
var_dump($textProcessor->transformToXml($document));

// A stylesheet that doesn't compile.
$broken = new DOMDocument;
$broken->loadXML('<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:template match="/"><xsl:value-of select="count("/></xsl:template></xsl:stylesheet>');
var_dump($textProcessor->importStylesheet($broken));
$notXsl = new DOMDocument;
$notXsl->loadXML('<root/>');
var_dump($textProcessor->importStylesheet($notXsl));

// Errors as LibXMLError objects.
libxml_use_internal_errors(true);
var_dump($textProcessor->importStylesheet($broken));
foreach (libxml_get_errors() as $libxmlError) {
    echo trim($libxmlError->message), "\n";
}
libxml_clear_errors();
libxml_use_internal_errors(false);
