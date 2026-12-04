<?php
// The fileinfo extension on the bundled magic database: finfo_buffer()
// and finfo_file() in every mode, mime_content_type() on paths and
// streams, the finfo class, flags, and the errors of each function.
$samples = [
    'png' => "\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x02\0\0\0\x90wS\xde",
    'gif' => "GIF89a\x01\0\x01\0\x80\0\0\xff\xff\xff\0\0\0!\xf9\x04\x01\0\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;",
    'jpeg' => "\xff\xd8\xff\xe0\0\x10JFIF\0\x01\x01\0\0\x01\0\x01\0\0\xff\xdb\0C\0",
    'pdf' => "%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\n",
    'zip' => "PK\x03\x04\x14\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x01\0\0\0a",
    'gzip' => gzencode('compressed text'),
    'json' => '{"name": "nphp", "list": [1, 2, 3]}',
    'php' => "<?php\necho 'hello';\n",
    'html' => "<!DOCTYPE html>\n<html><head><title>x</title></head><body></body></html>\n",
    'xml' => "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<root/>\n",
    'shell' => "#!/bin/sh\necho hi\n",
    'utf8' => "Xin chào thế giới\n",
    'utf16' => "\xff\xfeh\0e\0l\0l\0o\0",
    'csv' => "a,b,c\n1,2,3\n4,5,6\n",
    'empty' => '',
    'short' => 'x',
    'binary' => "\0\x01\x02\x03\x04\x05\x06\x07\x08\x09",
    'elf' => "\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0\x02\0>\0\x01\0\0\0",
];

echo "--- finfo_buffer\n";
$modes = [
    'none' => FILEINFO_NONE,
    'mime' => FILEINFO_MIME,
    'type' => FILEINFO_MIME_TYPE,
    'encoding' => FILEINFO_MIME_ENCODING,
    'extension' => FILEINFO_EXTENSION,
    'apple' => FILEINFO_APPLE,
];
foreach ($modes as $modeName => $modeFlags) {
    $finfo = finfo_open($modeFlags);
    foreach ($samples as $sampleName => $sampleBytes) {
        echo "$modeName $sampleName: ";
        var_dump(finfo_buffer($finfo, $sampleBytes));
    }
}
$continueInfo = new finfo(FILEINFO_CONTINUE);
var_dump($continueInfo->buffer($samples['zip']));
var_dump($continueInfo->buffer($samples['php'], FILEINFO_MIME_TYPE));
var_dump($continueInfo->buffer($samples['php']));

echo "--- finfo_file\n";
$tempDir = sys_get_temp_dir() . '/nphp_fileinfo_function_test';
@mkdir($tempDir);
$finfo = new finfo(FILEINFO_MIME);
foreach ($samples as $sampleName => $sampleBytes) {
    file_put_contents("$tempDir/$sampleName", $sampleBytes);
    var_dump($sampleName, $finfo->file("$tempDir/$sampleName"), finfo_file($finfo, "$tempDir/$sampleName", FILEINFO_NONE), mime_content_type("$tempDir/$sampleName"));
}
var_dump($finfo->file($tempDir), mime_content_type($tempDir));
var_dump(finfo_file($finfo, 'data://text/plain;base64,' . base64_encode($samples['gif'])));
var_dump(finfo_file($finfo, "$tempDir/missing"));
var_dump(mime_content_type("$tempDir/missing"));
$stream = fopen("$tempDir/png", 'r');
fread($stream, 3);
var_dump(mime_content_type($stream), ftell($stream));
fclose($stream);

echo "--- objects and flags\n";
var_dump($finfo, finfo_close($finfo));
var_dump(finfo_set_flags($finfo, FILEINFO_MIME_TYPE), $finfo->file("$tempDir/pdf"));
var_dump($finfo->set_flags(FILEINFO_NONE), $finfo->buffer($samples['gif']));
var_dump(FILEINFO_NONE, FILEINFO_SYMLINK, FILEINFO_MIME, FILEINFO_MIME_TYPE, FILEINFO_MIME_ENCODING, FILEINFO_DEVICES, FILEINFO_CONTINUE, FILEINFO_PRESERVE_ATIME, FILEINFO_RAW, FILEINFO_APPLE, FILEINFO_EXTENSION);
try {
    clone $finfo;
} catch (Error $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}
try {
    serialize($finfo);
} catch (Exception $error) {
    echo get_class($error), ': ', $error->getMessage(), "\n";
}
$uninitialized = (new ReflectionClass('finfo'))->newInstanceWithoutConstructor();
foreach (['set_flags' => [0], 'file' => [__FILE__], 'buffer' => ['x']] as $methodName => $arguments) {
    try {
        $uninitialized->$methodName(...$arguments);
    } catch (Error $error) {
        echo get_class($error), ': ', $error->getMessage(), "\n";
    }
}

echo "--- errors\n";
var_dump(finfo_open(FILEINFO_NONE, "$tempDir/missing.mgc"));
try {
    new finfo(FILEINFO_NONE, "$tempDir/missing.mgc");
} catch (Exception $error) {
    echo get_class($error), ': ', basename($error->getMessage()), "\n";
}
foreach ([fn () => finfo_open(FILEINFO_NONE, "bad\0name"), fn () => finfo_file(finfo_open(), ''), fn () => finfo_file(finfo_open(), "bad\0name"), fn () => mime_content_type(''), fn () => mime_content_type("bad\0name"), fn () => mime_content_type(42)] as $failingCall) {
    try {
        var_dump($failingCall());
    } catch (Throwable $error) {
        echo get_class($error), ': ', $error->getMessage(), "\n";
    }
}
var_dump(finfo_buffer(finfo_open(), 'x', FILEINFO_NONE, null));

array_map('unlink', glob("$tempDir/*"));
rmdir($tempDir);
