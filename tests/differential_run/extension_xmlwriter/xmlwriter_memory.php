<?php
// XMLWriter writing to memory: elements, attributes, namespaces,
// comments, CDATA, PIs, a DTD, indentation and the output functions.

$xmlWriter = new XMLWriter();
var_dump($xmlWriter->openMemory());
$xmlWriter->setIndent(true);
$xmlWriter->setIndentString('  ');
$xmlWriter->startDocument('1.0', 'UTF-8', 'yes');
$xmlWriter->startDtd('catalog', null, 'catalog.dtd');
$xmlWriter->writeDtdElement('catalog', '(book*)');
$xmlWriter->writeDtdAttlist('book', 'id ID #REQUIRED');
$xmlWriter->writeDtdEntity('author', 'Someone');
$xmlWriter->endDtd();
$xmlWriter->startElement('catalog');
$xmlWriter->writeAttribute('version', '2 & "more"');
$xmlWriter->startElementNs('x', 'book', 'urn:example');
$xmlWriter->writeAttributeNs('x', 'id', 'urn:example', 'b<1>');
$xmlWriter->startAttribute('lang');
$xmlWriter->text('en');
$xmlWriter->endAttribute();
$xmlWriter->writeElement('title', 'Tom & Jerry <3');
$xmlWriter->writeElement('empty');
$xmlWriter->writeElementNs('x', 'note', 'urn:other', 'text');
$xmlWriter->writeComment(' a comment ');
$xmlWriter->writeCdata('raw <data>');
$xmlWriter->writePi('php', 'echo 1;');
$xmlWriter->startElement('mixed');
$xmlWriter->text('a');
$xmlWriter->writeRaw('<b>bold</b>');
$xmlWriter->fullEndElement();
$xmlWriter->endElement();
$xmlWriter->endElement();
var_dump($xmlWriter->endDocument());
echo $xmlWriter->outputMemory();

// Without emptying the buffer, the output stays.
$secondWriter = xmlwriter_open_memory();
xmlwriter_start_element($secondWriter, 'a');
xmlwriter_text($secondWriter, 'x');
xmlwriter_end_element($secondWriter);
var_dump(xmlwriter_output_memory($secondWriter, false));
var_dump(xmlwriter_flush($secondWriter, false));
var_dump(xmlwriter_flush($secondWriter));
var_dump(xmlwriter_flush($secondWriter));

// toMemory() makes an object of the called class.
class TracingWriter extends XMLWriter
{
    public function __construct()
    {
        echo "constructed\n";
    }
}
$staticWriter = TracingWriter::toMemory();
var_dump(get_class($staticWriter));
$staticWriter->writeElement('item', 'one');
var_dump($staticWriter->outputMemory());

// Errors.
$freshWriter = new XMLWriter();
try {
    $freshWriter->text('x');
} catch (Error $caughtError) {
    echo get_class($caughtError), ': ', $caughtError->getMessage(), "\n";
}
try {
    $xmlWriter->startElement('1bad');
} catch (ValueError $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
try {
    xmlwriter_start_element($secondWriter, 'has space');
} catch (ValueError $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
try {
    $xmlWriter->writeAttributeNs(null, '', null, 'v');
} catch (ValueError $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
try {
    clone $xmlWriter;
} catch (Error $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
try {
    xmlwriter_open_uri('');
} catch (ValueError $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
try {
    XMLWriter::toStream('not a stream');
} catch (TypeError $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
