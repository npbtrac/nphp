<?php
// The libxml extension: messages as warnings or LibXMLError objects, the
// user entity loader, and file access through PHP's streams.

var_dump(libxml_use_internal_errors());
var_dump(libxml_get_errors(), libxml_get_last_error());

$document = new DOMDocument();
var_dump($document->loadXML('<root attr="1" attr="2"/>'));

var_dump(libxml_use_internal_errors(true));
var_dump($document->loadXML('<root attr="1" attr="2"/>'));
foreach (libxml_get_errors() as $error) {
    var_dump($error instanceof LibXMLError, $error->level, $error->line, $error->column > 0);
    var_dump(trim($error->message));
}
var_dump(libxml_get_last_error() instanceof LibXMLError);
libxml_clear_errors();
var_dump(libxml_get_errors(), libxml_get_last_error());
var_dump(libxml_use_internal_errors(false));

// A file read through a stream wrapper PHP code provides.
class MemoryWrapper
{
    public $context;
    private int $position = 0;
    private static string $source = '<?xml version="1.0"?><note><to>Ann</to></note>';

    public function stream_open(string $path, string $mode, int $options, ?string &$opened): bool
    {
        return true;
    }

    public function stream_read(int $count): string
    {
        $chunk = substr(self::$source, $this->position, $count);
        $this->position += strlen($chunk);
        return $chunk;
    }

    public function stream_eof(): bool
    {
        return $this->position >= strlen(self::$source);
    }

    public function stream_stat(): array
    {
        return [];
    }

    public function url_stat(string $path, int $flags): array
    {
        return ['size' => strlen(self::$source)];
    }
}

stream_wrapper_register('memory', 'MemoryWrapper');
$document = new DOMDocument();
var_dump($document->load('memory://note.xml'));
var_dump($document->documentElement->textContent);

// The user entity loader resolves an external entity.
libxml_set_external_entity_loader(function ($publicId, $systemId, $context) {
    echo "loading ", $systemId, "\n";
    var_dump(array_keys($context));
    $stream = fopen('php://memory', 'w+');
    fwrite($stream, 'from the loader');
    rewind($stream);
    return $stream;
});
var_dump(is_callable(libxml_get_external_entity_loader()));
$document = new DOMDocument();
$document->substituteEntities = true;
$document->loadXML('<!DOCTYPE r [<!ENTITY e SYSTEM "entity.txt">]><r>&e;</r>');
var_dump($document->documentElement->textContent);
libxml_set_external_entity_loader(null);
var_dump(libxml_get_external_entity_loader());

var_dump(LIBXML_NOENT, LIBXML_NOBLANKS, LIBXML_ERR_FATAL, LIBXML_HTML_NOIMPLIED);
