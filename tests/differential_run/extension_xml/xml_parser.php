<?php
// The xml extension: the expat-style parser on libxml2's SAX parser, its
// handlers, options, target encodings and xml_parse_into_struct().
$document = '<?xml version="1.0"?><!DOCTYPE r [<!ENTITY e "ent">]>'
    . '<root a="1" b="é"><c>text &amp; &e; <![CDATA[cd]]></c><!-- note --><?pi data?><d/>'
    . "\n  <e x='y'>  </e></root>";

echo "--- parse into struct\n";
$parser = xml_parser_create();
var_dump(xml_parse_into_struct($parser, $document, $valueItems, $indexMap));
print_r($valueItems);
print_r($indexMap);

echo "--- options\n";
$parser = xml_parser_create("ISO-8859-1");
var_dump(xml_parser_get_option($parser, XML_OPTION_CASE_FOLDING), xml_parser_get_option($parser, XML_OPTION_TARGET_ENCODING));
var_dump(xml_parser_set_option($parser, XML_OPTION_CASE_FOLDING, 0), xml_parser_set_option($parser, XML_OPTION_SKIP_WHITE, 1));
var_dump(xml_parser_set_option($parser, XML_OPTION_SKIP_TAGSTART, 2), xml_parser_set_option($parser, XML_OPTION_TARGET_ENCODING, "us-ascii"));
var_dump(xml_parser_get_option($parser, XML_OPTION_SKIP_TAGSTART), xml_parser_get_option($parser, XML_OPTION_TARGET_ENCODING));
xml_parse_into_struct($parser, $document, $valueItems, $indexMap);
print_r($valueItems);
foreach ([[99, 1], [XML_OPTION_TARGET_ENCODING, "EBCDIC"]] as [$optionNumber, $optionValue]) {
    try {
        xml_parser_set_option($parser, $optionNumber, $optionValue);
    } catch (ValueError $caughtError) {
        echo $caughtError->getMessage(), "\n";
    }
}
var_dump(xml_parser_set_option($parser, XML_OPTION_SKIP_TAGSTART, -1));
try {
    xml_parser_create("EBCDIC");
} catch (ValueError $caughtError) {
    echo $caughtError->getMessage(), "\n";
}

echo "--- handlers\n";
$parser = xml_parser_create_ns("ISO-8859-1", "#");
xml_set_element_handler(
    $parser,
    function ($eventParser, $tagName, $attributeMap) { echo "start $tagName ", json_encode($attributeMap), "\n"; },
    function ($eventParser, $tagName) { echo "end $tagName\n"; }
);
xml_set_character_data_handler($parser, function ($eventParser, $textData) { echo "data [", bin2hex($textData), "]\n"; });
xml_set_default_handler($parser, function ($eventParser, $textData) { echo "default [$textData]\n"; });
xml_set_processing_instruction_handler($parser, function ($eventParser, $targetName, $instructionData) { echo "pi $targetName $instructionData\n"; });
xml_set_start_namespace_decl_handler($parser, function ($eventParser, $prefixName, $namespaceUri) { echo "namespace $prefixName $namespaceUri\n"; });
var_dump(xml_parse($parser, '<x:a xmlns:x="urn:x" x:y="1" z="2">hé<!-- c --><?t d?>&amp;<b/>', false));
var_dump(xml_parse($parser, '</x:a>', true));
var_dump(xml_get_error_code($parser), xml_get_current_line_number($parser));

echo "--- default handler only\n";
$parser = xml_parser_create();
xml_set_default_handler($parser, function ($eventParser, $textData) { echo "[$textData]"; });
xml_parse($parser, '<a b="c">x<!--y--><?p q?><e/></a>', true);
echo "\n";

echo "--- errors\n";
$parser = xml_parser_create();
var_dump(xml_parse($parser, "<a>\n<b></a>", true), xml_get_error_code($parser));
var_dump(xml_error_string(XML_ERROR_TAG_MISMATCH), xml_error_string(0), xml_error_string(1000), xml_error_string(-1));
$parser = xml_parser_create();
var_dump(xml_parse($parser, "<a></a><b/>", true), xml_get_error_code($parser) === XML_ERROR_NONE);

echo "--- object methods\n";
class TagCollector
{
    public array $seenItems = [];

    public function openTag($eventParser, $tagName, $attributeMap) { $this->seenItems[] = "<$tagName>"; }
    public function closeTag($eventParser, $tagName) { $this->seenItems[] = "</$tagName>"; }
}
$parser = xml_parser_create();
$tagCollector = new TagCollector();
xml_set_element_handler($parser, [$tagCollector, 'openTag'], [$tagCollector, 'closeTag']);
xml_parse($parser, '<q><r/></q>', true);
echo implode("", $tagCollector->seenItems), "\n";
try {
    xml_set_character_data_handler($parser, 'missing_method');
} catch (ValueError $caughtError) {
    echo $caughtError->getMessage(), "\n";
}

echo "--- exceptions stop the handlers\n";
$parser = xml_parser_create();
xml_set_element_handler($parser, function ($eventParser, $tagName) { echo "open $tagName\n"; throw new RuntimeException("stop at $tagName"); }, null);
try {
    xml_parse($parser, '<a><b/></a>', true);
} catch (RuntimeException $caughtError) {
    echo get_class($caughtError), ": ", $caughtError->getMessage(), "\n";
}

echo "--- recursion\n";
$parser = xml_parser_create();
xml_set_element_handler($parser, function ($eventParser) {
    try {
        xml_parse($eventParser, '<x/>', true);
    } catch (Error $caughtError) {
        echo $caughtError->getMessage(), "\n";
    }
    try {
        xml_set_character_data_handler($eventParser, null);
    } catch (Error $caughtError) {
        echo $caughtError->getMessage(), "\n";
    }
}, null);
xml_parse($parser, '<a/>', true);
var_dump($parser instanceof XMLParser);
