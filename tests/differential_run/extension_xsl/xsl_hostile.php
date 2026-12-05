<?php
// Hostile stylesheets: endless recursion, too many variables, documents
// loaded by the stylesheet, a stylesheet that imports itself and bad
// arguments must give PHP's warnings, never a crash.

$document = new DOMDocument;
$document->loadXML('<root><a/></root>');

function runStylesheet(string $stylesheetText, ?callable $configure = null): void
{
    global $document;
    $stylesheet = new DOMDocument;
    $stylesheet->loadXML($stylesheetText);
    $processor = new XSLTProcessor;
    if ($configure !== null) {
        $configure($processor);
    }
    var_dump($processor->importStylesheet($stylesheet));
    var_dump($processor->transformToXml($document));
}

// Endless recursion stops at $maxTemplateDepth.
$recursive = '<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:template match="/"><xsl:call-template name="loop"/></xsl:template><xsl:template name="loop"><x><xsl:call-template name="loop"/></x></xsl:template></xsl:stylesheet>';
runStylesheet($recursive, function (XSLTProcessor $processor) {
    $processor->maxTemplateDepth = 20;
});

// Too many variables stop at $maxTemplateVars.
$variables = '<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:template match="/"><xsl:call-template name="loop"><xsl:with-param name="n" select="0"/></xsl:call-template></xsl:template><xsl:template name="loop"><xsl:param name="n"/><xsl:variable name="v" select="$n"/><xsl:if test="$n &lt; 100"><xsl:call-template name="loop"><xsl:with-param name="n" select="$n + 1"/></xsl:call-template></xsl:if></xsl:template></xsl:stylesheet>';
runStylesheet($variables, function (XSLTProcessor $processor) {
    $processor->maxTemplateVars = 10;
});

// A document() that isn't there, and reading files forbidden.
$documentCall = '<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:template match="/"><n><xsl:value-of select="count(document(\'' . __DIR__ . '/no-such-file.xml\')/*)"/></n></xsl:template></xsl:stylesheet>';
runStylesheet($documentCall);
$readOwn = '<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:template match="/"><n><xsl:value-of select="name(document(\'\')/*)"/></n></xsl:template></xsl:stylesheet>';
runStylesheet($readOwn, function (XSLTProcessor $processor) {
    $processor->setSecurityPrefs(XSL_SECPREF_READ_FILE);
});

// Arguments that aren't XML nodes.
$processor = new XSLTProcessor;
foreach ([fn() => $processor->transformToXml(new ArrayObject), fn() => $processor->importStylesheet(new DOMText('x'))] as $failingCall) {
    try {
        var_dump($failingCall());
    } catch (Throwable $error) {
        echo get_class($error), ': ', $error->getMessage(), "\n";
    }
}
