<?php
// XMLWriter writing to a file (through the streams) and to a stream.

$targetPath = sys_get_temp_dir() . '/nphp_xmlwriter_' . getmypid() . '.xml';

$fileWriter = xmlwriter_open_uri($targetPath);
var_dump(get_class($fileWriter));
xmlwriter_start_document($fileWriter, '1.0', 'UTF-8');
xmlwriter_write_element($fileWriter, 'root', 'content');
xmlwriter_end_document($fileWriter);
var_dump(xmlwriter_flush($fileWriter));
var_dump(file_get_contents($targetPath));

// A writer freed without flushing still writes what it holds.
$objectWriter = XMLWriter::toUri($targetPath);
$objectWriter->startElement('second');
$objectWriter->text('freed');
$objectWriter->endElement();
unset($objectWriter);
var_dump(file_get_contents($targetPath));
unlink($targetPath);

var_dump(@xmlwriter_open_uri('no/such/folder/file.xml'));
try {
    XMLWriter::toUri('no/such/folder/file.xml');
} catch (ValueError $caughtError) {
    echo $caughtError->getMessage(), "\n";
}

$memoryStream = fopen('php://memory', 'w+');
$streamWriter = XMLWriter::toStream($memoryStream);
$streamWriter->startElement('list');
$streamWriter->writeElement('item', 'a');
$streamWriter->endElement();
var_dump($streamWriter->flush());
var_dump($streamWriter->outputMemory());
unset($streamWriter);
rewind($memoryStream);
var_dump(stream_get_contents($memoryStream));

$outputStream = fopen('php://output', 'w');
$lateWriter = XMLWriter::toStream($outputStream);
$lateWriter->writeElement('late', 'written at the end');
echo "before the end\n";
