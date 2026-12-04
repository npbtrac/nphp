<?php
// A .phar file built byte by byte (as php-src's phar_test.inc builds them,
// since phar.readonly stops writing here), then read through phar://, the
// Phar and PharFileInfo classes, include and mapPhar().

function buildPharBytes(array $fileItems, string $aliasName, int $signatureFlag): string
{
    $stubText = "<?php\nPhar::mapPhar('$aliasName');\necho 'stub ran', \"\\n\";\nreturn include 'phar://$aliasName/main.php';\n__HALT_COMPILER(); ?>\r\n";
    $entryBytes = '';
    $contentBytes = '';
    foreach ($fileItems as $entryName => [$entryContent, $isCompressed]) {
        $storedContent = $isCompressed ? gzdeflate($entryContent) : $entryContent;
        $entryBytes .= pack('V', strlen($entryName)) . $entryName
            . pack('VVVVVV', strlen($entryContent), 1700000000, strlen($storedContent), crc32($entryContent), 0x1B6 | ($isCompressed ? 0x1000 : 0), 0);
        $contentBytes .= $storedContent;
    }
    $headerBytes = pack('V', count($fileItems)) . "\x11\x10" . pack('V', 0x10000)
        . pack('V', strlen($aliasName)) . $aliasName . pack('V', 0);
    $manifestBytes = $headerBytes . $entryBytes;
    $pharBytes = $stubText . pack('V', strlen($manifestBytes)) . $manifestBytes . $contentBytes;
    $hashName = [1 => 'md5', 2 => 'sha1', 3 => 'sha256', 4 => 'sha512'][$signatureFlag];
    return $pharBytes . hash($hashName, $pharBytes, true) . pack('V', $signatureFlag) . 'GBMB';
}

$pharPath = sys_get_temp_dir() . '/nphp_phar_read_' . getmypid() . '.phar';
file_put_contents($pharPath, buildPharBytes([
    'main.php' => ["<?php\necho 'main: ', __FILE__ === 'phar://' . realpath(\$GLOBALS['pharPath'] ?? '') . '/main.php' ? 'phar path' : __FILE__, \"\\n\";\nreturn 'main result';\n", false],
    'lib/helper.php' => ["<?php\nreturn strtoupper('helper');\n", true],
    'data/notes.txt' => [str_repeat("note line\n", 50), true],
    'data/empty.txt' => ['', false],
], 'reader.phar', 4));

$pharUrl = 'phar://' . $pharPath;
var_dump(file_exists("$pharUrl/main.php"), is_dir("$pharUrl/lib"), is_file("$pharUrl/lib"), file_exists("$pharUrl/missing.php"));
var_dump(include "$pharUrl/lib/helper.php");
var_dump(strlen(file_get_contents("$pharUrl/data/notes.txt")), file_get_contents("$pharUrl/data/empty.txt"));
var_dump(filesize("$pharUrl/data/notes.txt"), filemtime("$pharUrl/main.php"));
$directoryEntries = scandir("$pharUrl/data");
var_dump($directoryEntries, scandir($pharUrl));
$entryHandle = fopen("$pharUrl/data/notes.txt", 'rb');
var_dump(fgets($entryHandle), fseek($entryHandle, -10, SEEK_END), fread($entryHandle, 100), feof($entryHandle));
fclose($entryHandle);
var_dump(@file_get_contents("$pharUrl/nothing.txt"));

$pharObject = new Phar($pharPath);
var_dump(count($pharObject), $pharObject->getAlias(), $pharObject->getVersion(), $pharObject->getSignature()['hash_type']);
var_dump($pharObject->getSignature()['hash'] === strtoupper(hash('sha512', substr(file_get_contents($pharPath), 0, -72))));
var_dump(isset($pharObject['lib/helper.php']), isset($pharObject['lib']), isset($pharObject['missing']));
$entryInfo = $pharObject['data/notes.txt'];
var_dump(get_class($entryInfo), $entryInfo->getFilename(), $entryInfo->getSize(), $entryInfo->getCompressedSize() < 500);
var_dump($entryInfo->isCompressed(), $entryInfo->isCompressed(Phar::GZ), $entryInfo->getCRC32() === crc32(str_repeat("note line\n", 50)), strlen($entryInfo->getContent()));
var_dump(substr($pharObject->getStub(), 0, 20), Phar::apiVersion(), Phar::canWrite(), Phar::isValidPharFilename('a.phar'), Phar::isValidPharFilename('a.txt'));
try {
    $pharObject->addFromString('new.txt', 'x');
} catch (BadMethodCallException $caughtError) {
    echo get_class($caughtError), ': ', str_replace($pharPath, 'ARCHIVE', $caughtError->getMessage()), "\n";
}
try {
    $pharObject['missing.txt'];
} catch (BadMethodCallException $caughtError) {
    echo get_class($caughtError), ': ', $caughtError->getMessage(), "\n";
}
foreach (new RecursiveIteratorIterator($pharObject) as $entryPath => $fileInfo) {
    echo str_replace($pharPath, 'ARCHIVE', $entryPath), ' ', $fileInfo->getSize(), "\n";
}

// Running the archive: its stub maps it and includes from it.
var_dump(include $pharPath);
var_dump(Phar::running(), str_replace($pharPath, 'ARCHIVE', 'phar://' . $pharPath));

// A broken signature and a missing archive.
$brokenBytes = file_get_contents($pharPath);
$brokenBytes[strlen($brokenBytes) - 80] = $brokenBytes[strlen($brokenBytes) - 80] === 'a' ? 'b' : 'a';
$brokenPath = sys_get_temp_dir() . '/nphp_phar_broken_' . getmypid() . '.phar';
file_put_contents($brokenPath, $brokenBytes);
try {
    new Phar($brokenPath);
} catch (UnexpectedValueException $caughtError) {
    echo str_replace($brokenPath, 'BROKEN', $caughtError->getMessage()), "\n";
}
unlink($brokenPath);
unlink($pharPath);
