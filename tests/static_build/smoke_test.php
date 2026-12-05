<?php
// Run by CI's static musl build (.github/workflows/ci.yml): the output
// must equal smoke_test.expected, which is what the reference PHP prints
// (regenerate it with: tools/run_in_docker.sh php tests/static_build/smoke_test.php
// > tests/static_build/smoke_test.expected).

// PCRE2, PHP's bundled copy.
var_dump(PCRE_VERSION);
var_dump(preg_match('/(?<n>\d+)/u', 'ab12', $m), $m['n']);
var_dump(preg_replace_callback('/\p{Lu}/u', fn ($c) => strtolower($c[0]), 'ÀBC'));

// Nested values go through the stack limit check, which must see the
// main thread's whole stack under musl too.
var_dump(json_encode(['k' => 'é', 'list' => [1, [2, [3]]]]));
var_dump(json_decode('{"a":{"b":[1,2]}}', true));
$deep = 'x';
for ($i = 0; $i < 2000; $i++) {
    $deep = [$deep];
}
var_dump(strlen(json_encode($deep, 0, 5000)));
var_dump(filter_var([[1, 'a@b.co']], FILTER_VALIDATE_EMAIL, FILTER_REQUIRE_ARRAY));

// The other bundled extensions.
var_dump(hash('sha256', 'a'), ctype_digit('12'));
var_dump(filter_var('a@b.co', FILTER_VALIDATE_EMAIL));
var_dump((new Random\Randomizer(new Random\Engine\Mt19937(1)))->getInt(1, 100));

// uriparser and lexbor, PHP's bundled copies.
var_dump((new Uri\Rfc3986\Uri('HTTP://Example.COM/a/../b'))->toString());
var_dump((new Uri\WhatWg\Url('https://xn--mnchen-3ya.de/ä'))->toUnicodeString());

// libxml2, built from source: DOM, XPath, the SAX parser and the writer.
$document = new DOMDocument();
$document->loadXML("<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><root a=\"1\"><item>\xe9</item></root>");
var_dump((new DOMXPath($document))->evaluate("string(/root/item)"), $document->documentElement->getAttribute("a"));
$parser = xml_parser_create();
var_dump(xml_parse_into_struct($parser, "<a><b>c</b></a>", $values), count($values));
$writer = new XMLWriter();
$writer->openMemory();
$writer->writeElement("x", "y");
var_dump($writer->outputMemory());
// libzip, on the bundled zlib.
$zipPath = sys_get_temp_dir() . '/nphp_static_smoke_test.zip';
$zipArchive = new ZipArchive();
var_dump($zipArchive->open($zipPath, ZipArchive::CREATE | ZipArchive::OVERWRITE), $zipArchive->addFromString('a.txt', str_repeat('zip ', 100)), $zipArchive->close());
var_dump($zipArchive->open($zipPath, ZipArchive::CHECKCONS), $zipArchive->statIndex(0)['comp_size'], strlen($zipArchive->getFromName('a.txt')), $zipArchive->close());
unlink($zipPath);
// The resolver shim (musl's res_search()); a mask with no type queries nothing.
var_dump(dns_get_record('example.invalid', 0));
