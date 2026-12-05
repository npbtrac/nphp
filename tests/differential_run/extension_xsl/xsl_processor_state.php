<?php
// XSLTProcessor's properties, security preferences, PHP functions called
// by a stylesheet as strings, and the errors of its methods, compared
// with PHP. No DOM object is handed to PHP code here.

$processor = new XSLTProcessor;
var_dump($processor);
var_dump(XSL_CLONE_AUTO, XSL_CLONE_NEVER, XSL_CLONE_ALWAYS, XSL_SECPREF_NONE, XSL_SECPREF_DEFAULT);
var_dump(is_int(LIBXSLT_VERSION), is_string(LIBXSLT_DOTTED_VERSION), is_int(LIBEXSLT_VERSION));

// Validated properties.
$processor->maxTemplateDepth = 12;
$processor->maxTemplateVars = "40";
var_dump($processor->maxTemplateDepth, $processor->maxTemplateVars);
foreach ([-1, "-5"] as $badValue) {
    try {
        $processor->maxTemplateDepth = $badValue;
    } catch (ValueError $error) {
        echo get_class($error), ': ', $error->getMessage(), "\n";
    }
}
try {
    $processor->maxTemplateVars = "many";
} catch (TypeError $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}
try {
    unset($processor->maxTemplateVars);
} catch (Error $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}
var_dump($processor->maxTemplateDepth, $processor->maxTemplateVars);
$processor->maxTemplateDepth++;
var_dump($processor->maxTemplateDepth);
$processor->doXInclude = 1;
var_dump($processor->doXInclude);
try {
    clone $processor;
} catch (Error $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}

// Security preferences.
var_dump($processor->getSecurityPrefs());
var_dump($processor->setSecurityPrefs(XSL_SECPREF_NONE), $processor->getSecurityPrefs());
$processor->setSecurityPrefs(XSL_SECPREF_DEFAULT);
var_dump($processor->setProfiling(null));

// Methods before a stylesheet.
$document = new DOMDocument;
$document->loadXML('<items><item>b</item><item>a</item></items>');
try {
    $processor->transformToXml($document);
} catch (Error $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}
try {
    $processor->importStylesheet(new stdClass);
} catch (TypeError $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}

// PHP functions.
function shout(string $text): string
{
    return strtoupper($text) . '!';
}

class TextHelper
{
    public static function wrap(string $text, string $mark): string
    {
        return $mark . $text . $mark;
    }
}

$stylesheet = new DOMDocument;
$stylesheet->loadXML(<<<'XSL'
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:php="http://php.net/xsl" xmlns:my="urn:my">
  <xsl:output method="text"/>
  <xsl:template match="/">
    <xsl:for-each select="//item">
      <xsl:value-of select="php:functionString('shout', .)"/>
      <xsl:text> </xsl:text>
      <xsl:value-of select="php:function('TextHelper::wrap', string(.), '*')"/>
      <xsl:text> </xsl:text>
      <xsl:value-of select="my:twice(string(.))"/>
      <xsl:text>&#10;</xsl:text>
    </xsl:for-each>
    <xsl:value-of select="php:functionString('strlen', //items)"/>
    <xsl:text> </xsl:text>
    <xsl:value-of select="php:function('is_bool', true())"/>
  </xsl:template>
</xsl:stylesheet>
XSL);
$processor->importStylesheet($stylesheet);
try {
    $processor->transformToXml($document);
} catch (Error $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}
$processor->registerPHPFunctionNS('urn:my', 'twice', fn(string $text): string => $text . $text);
$processor->registerPHPFunctions(['shout', 'TextHelper::wrap']);
try {
    $processor->transformToXml($document);
} catch (Error $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}
$processor->registerPHPFunctions('strlen');
$processor->registerPHPFunctions(['is_bool' => fn($value) => $value ? 'yes' : 'no']);
var_dump($processor->transformToXml($document));
$processor->registerPHPFunctions();
var_dump($processor->transformToXml($document));

// A PHP function that throws stops the transformation.
$processor->registerPHPFunctionNS('urn:my', 'twice', function (string $text): string {
    throw new RuntimeException("no twice for $text");
});
try {
    $processor->transformToXml($document);
} catch (RuntimeException $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}

// Registration errors.
foreach ([
    fn() => $processor->registerPHPFunctions('no_such_function'),
    fn() => $processor->registerPHPFunctions(''),
    fn() => $processor->registerPHPFunctions(['no_such_function']),
    fn() => $processor->registerPHPFunctions(['' => 'strlen']),
    fn() => $processor->registerPHPFunctionNS('http://php.net/xsl', 'f', 'strlen'),
    fn() => $processor->registerPHPFunctionNS('urn:x', 'a:b', 'strlen'),
    fn() => $processor->registerPHPFunctionNS('urn:x', "a\0", 'strlen'),
] as $failingCall) {
    try {
        $failingCall();
    } catch (Error $error) {
        echo get_class($error), ': ', $error->getMessage(), "\n";
    }
}

// Security preferences stop writing files.
$writer = new DOMDocument;
$writer->loadXML('<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:exsl="http://exslt.org/common" extension-element-prefixes="exsl"><xsl:template match="/"><exsl:document href="' . __DIR__ . '/xsl_written.tmp" method="text">x</exsl:document></xsl:template></xsl:stylesheet>');
$writing = new XSLTProcessor;
$writing->importStylesheet($writer);
var_dump($writing->transformToXml($document));
var_dump(file_exists(__DIR__ . '/xsl_written.tmp'));
