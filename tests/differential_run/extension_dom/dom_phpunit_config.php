<?php
// What PHPUnit does with its XML configuration: PHPUnit\Util\Xml\Loader
// loads it, the Validator checks it against the schema with
// schemaValidateSource(), and the migrations rewrite it with DOM calls.

$configuration = <<<'XML'
<?xml version="1.0" encoding="UTF-8"?>
<phpunit xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"
         xsi:noNamespaceSchemaLocation="phpunit.xsd"
         bootstrap="vendor/autoload.php"
         colors="true">
    <testsuites>
        <testsuite name="Unit">
            <directory>tests/Unit</directory>
        </testsuite>
        <testsuite name="Feature">
            <directory suffix="Test.php">tests/Feature</directory>
        </testsuite>
    </testsuites>
    <source>
        <include>
            <directory>app</directory>
        </include>
    </source>
    <php>
        <env name="APP_ENV" value="testing"/>
        <env name="DB_DATABASE" value=":memory:"/>
    </php>
</phpunit>
XML;

$schema = <<<'XSD'
<?xml version="1.0" encoding="UTF-8"?>
<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" elementFormDefault="qualified">
    <xs:element name="phpunit" type="phpUnitType"/>
    <xs:complexType name="phpUnitType">
        <xs:all>
            <xs:element name="testsuites" type="testSuitesType" minOccurs="0"/>
            <xs:element name="source" type="sourceType" minOccurs="0"/>
            <xs:element name="php" type="phpType" minOccurs="0"/>
        </xs:all>
        <xs:attribute name="bootstrap" type="xs:anyURI"/>
        <xs:attribute name="colors" type="xs:boolean" default="false"/>
        <xs:attribute name="cacheDirectory" type="xs:anyURI"/>
    </xs:complexType>
    <xs:complexType name="testSuitesType">
        <xs:sequence>
            <xs:element name="testsuite" maxOccurs="unbounded">
                <xs:complexType>
                    <xs:sequence>
                        <xs:element name="directory" maxOccurs="unbounded">
                            <xs:complexType>
                                <xs:simpleContent>
                                    <xs:extension base="xs:string">
                                        <xs:attribute name="suffix" type="xs:string" default="Test.php"/>
                                    </xs:extension>
                                </xs:simpleContent>
                            </xs:complexType>
                        </xs:element>
                    </xs:sequence>
                    <xs:attribute name="name" type="xs:string" use="required"/>
                </xs:complexType>
            </xs:element>
        </xs:sequence>
    </xs:complexType>
    <xs:complexType name="sourceType">
        <xs:sequence>
            <xs:element name="include">
                <xs:complexType>
                    <xs:sequence>
                        <xs:element name="directory" type="xs:string" maxOccurs="unbounded"/>
                    </xs:sequence>
                </xs:complexType>
            </xs:element>
        </xs:sequence>
    </xs:complexType>
    <xs:complexType name="phpType">
        <xs:sequence>
            <xs:element name="env" maxOccurs="unbounded">
                <xs:complexType>
                    <xs:attribute name="name" type="xs:string" use="required"/>
                    <xs:attribute name="value" type="xs:string" use="required"/>
                </xs:complexType>
            </xs:element>
        </xs:sequence>
    </xs:complexType>
</xs:schema>
XSD;

/** PHPUnit\Util\Xml\Loader::load(). */
function loadConfiguration(string $xmlText): DOMDocument
{
    $document = new DOMDocument;
    $document->preserveWhiteSpace = false;
    $internalErrors = libxml_use_internal_errors(true);
    $errorMessage = '';
    $loadResult = $document->loadXML($xmlText, LIBXML_NONET);
    foreach (libxml_get_errors() as $libxmlError) {
        $errorMessage .= "\n" . $libxmlError->message;
    }
    libxml_use_internal_errors($internalErrors);
    if ($loadResult === false || $errorMessage !== '') {
        throw new RuntimeException(trim($errorMessage));
    }
    return $document;
}

/** PHPUnit\TextUI\XmlConfiguration\Validator::validate(). */
function validateConfiguration(DOMDocument $document, string $schemaText): array
{
    $originalErrorHandling = libxml_use_internal_errors(true);
    $document->schemaValidateSource($schemaText);
    $errorItems = [];
    foreach (libxml_get_errors() as $libxmlError) {
        $errorItems[] = sprintf('line %d (%d/%d): %s', $libxmlError->line, $libxmlError->level, $libxmlError->code, trim($libxmlError->message));
    }
    libxml_clear_errors();
    libxml_use_internal_errors($originalErrorHandling);
    return $errorItems;
}

$document = loadConfiguration($configuration);
var_dump(validateConfiguration($document, $schema));
foreach ($document->getElementsByTagName('testsuite') as $suiteElement) {
    echo $suiteElement->attributes->getNamedItem('name')->nodeValue, ': ';
    foreach ($suiteElement->getElementsByTagName('directory') as $directoryElement) {
        echo $directoryElement->textContent, ' ';
    }
    echo "\n";
}

// A configuration the schema rejects.
$broken = loadConfiguration('<phpunit colors="sometimes" unknown="x"><testsuites><testsuite><file>a.php</file></testsuite></testsuites></phpunit>');
print_r(validateConfiguration($broken, $schema));

// Malformed XML.
try {
    loadConfiguration('<phpunit><testsuites></phpunit>');
} catch (RuntimeException $exception) {
    // libxml2 2.9 adds "Premature end of data" after the first error.
    echo get_class($exception), ': ', explode("\n", $exception->getMessage())[0], "\n";
}

// A migration: move <php> before <testsuites>, add an element, drop
// one.
$phpElement = $document->getElementsByTagName('php')->item(0);
$phpElement->remove();
$document->documentElement->prepend($phpElement);
$environmentElement = $document->createElement('env');
$document->getElementsByTagName('php')->item(0)->append($environmentElement);
var_dump($environmentElement->parentNode->nodeName);
$document->getElementsByTagName('source')->item(0)->remove();
$document->formatOutput = true;
echo $document->saveXML();
var_dump(validateConfiguration($document, $schema));
