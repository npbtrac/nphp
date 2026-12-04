<?php
// The zip extension's extraction (entry names cleaned as php-src does),
// streams (getStream(), the zip:// wrapper, seeking a stored entry,
// fstat()), addFile(), addGlob(), addPattern(), callbacks and the
// deprecated zip_*() functions.
$workFolder = sys_get_temp_dir() . '/nphp_zip_extract_stream';
$archivePath = $workFolder . '/archive.zip';

function removeTree(string $folderPath): void
{
    if (!is_dir($folderPath)) {
        @unlink($folderPath);
        return;
    }
    foreach (scandir($folderPath) as $entryName) {
        if ($entryName !== '.' && $entryName !== '..') {
            removeTree("$folderPath/$entryName");
        }
    }
    rmdir($folderPath);
}

function listTree(string $folderPath, string $prefixText = ''): array
{
    $listItems = [];
    $nameItems = scandir($folderPath);
    foreach ($nameItems as $entryName) {
        if ($entryName === '.' || $entryName === '..') {
            continue;
        }
        $entryPath = "$folderPath/$entryName";
        if (is_dir($entryPath)) {
            $listItems[] = "$prefixText$entryName/";
            array_push($listItems, ...listTree($entryPath, "$prefixText$entryName/"));
        } else {
            $entryText = file_get_contents($entryPath);
            $listItems[] = "$prefixText$entryName=" . (strlen($entryText) > 40 ? "(" . strlen($entryText) . " bytes)" : $entryText);
        }
    }
    return $listItems;
}

removeTree($workFolder);
mkdir($workFolder);
$zipArchive = new ZipArchive();
var_dump($zipArchive->open($archivePath, ZipArchive::CREATE));
foreach ([
    'plain.txt' => 'plain',
    '../../escape.txt' => 'escape',
    '/absolute/abs.txt' => 'absolute',
    'a/b/../c.txt' => 'dotdot',
    './here.txt' => 'here',
    'deep//double.txt' => 'double',
    'only/dir/' => '',
] as $entryName => $entryText) {
    var_dump($zipArchive->addFromString($entryName, $entryText));
}
var_dump($zipArchive->addFromString('stored.bin', '0123456789abcdef'));
var_dump($zipArchive->setCompressionName('stored.bin', ZipArchive::CM_STORE));
var_dump($zipArchive->addFromString('big.txt', str_repeat('0123456789', 3000)));
var_dump($zipArchive->close());

echo "--- extract\n";
var_dump($zipArchive->open($archivePath));
var_dump($zipArchive->extractTo("$workFolder/all"));
echo implode("\n", listTree("$workFolder/all")), "\n";
var_dump($zipArchive->extractTo("$workFolder/one", 'plain.txt'), listTree("$workFolder/one"));
var_dump($zipArchive->extractTo("$workFolder/some", ['stored.bin', 7, 'a/b/../c.txt']), listTree("$workFolder/some"));
var_dump($zipArchive->extractTo("$workFolder/none", 'missing.txt'), is_dir("$workFolder/none"));
var_dump($zipArchive->extractTo("$workFolder/empty", []), $zipArchive->extractTo(''));
var_dump(filemtime("$workFolder/all/plain.txt") === $zipArchive->statName('plain.txt')['mtime']);

echo "--- streams\n";
$entryStream = $zipArchive->getStream('plain.txt');
var_dump(get_resource_type($entryStream), stream_get_meta_data($entryStream));
var_dump(fread($entryStream, 3), feof($entryStream), fread($entryStream, 10), feof($entryStream));
var_dump(fstat($entryStream));
fclose($entryStream);
$storedStream = $zipArchive->getStreamName('stored.bin');
var_dump(stream_get_meta_data($storedStream)['seekable'], fseek($storedStream, 10), fread($storedStream, 3), ftell($storedStream));
var_dump(fseek($storedStream, -4, SEEK_END), fread($storedStream, 10), rewind($storedStream), fgets($storedStream));
fclose($storedStream);
$bigStream = $zipArchive->getStreamIndex($zipArchive->locateName('big.txt'));
var_dump(stream_get_meta_data($bigStream)['seekable'], fseek($bigStream, 5, SEEK_CUR), fread($bigStream, 5), fseek($bigStream, 0));
var_dump(strlen(stream_get_contents($bigStream)));
fclose($bigStream);
var_dump($zipArchive->getStream('missing'), $zipArchive->getStreamIndex(99), $zipArchive->getStreamName('missing'));
$wrapperStream = fopen("zip://$archivePath#plain.txt", 'r');
$metaData = stream_get_meta_data($wrapperStream);
$metaData['uri'] = basename($metaData['uri']);
var_dump($metaData, stream_get_contents($wrapperStream));
$fileStat = fstat($wrapperStream);
var_dump($fileStat['size'], $fileStat['mode'], $fileStat['nlink'], $fileStat['ino'], $fileStat['blocks'], $fileStat['mtime'] === $zipArchive->statName('plain.txt')['mtime']);
fclose($wrapperStream);
var_dump(file_get_contents("zip://$archivePath#stored.bin"), strlen(file_get_contents("zip://$archivePath#big.txt")));
var_dump(@file_get_contents("zip://$archivePath#missing.txt"), @fopen("zip://$archivePath#plain.txt", 'w'), @fopen("zip://$archivePath", 'r'));
var_dump(file_exists("zip://$archivePath#plain.txt"), copy("zip://$archivePath#plain.txt", "$workFolder/copied.txt"), file_get_contents("$workFolder/copied.txt"));
$zipArchive->close();

echo "--- add files\n";
file_put_contents("$workFolder/source-a.txt", 'source a');
file_put_contents("$workFolder/source-b.log", 'source b');
mkdir("$workFolder/pattern");
file_put_contents("$workFolder/pattern/one.txt", 'one');
file_put_contents("$workFolder/pattern/two.txt", 'two');
file_put_contents("$workFolder/pattern/three.md", 'three');
$addArchive = new ZipArchive();
var_dump($addArchive->open("$workFolder/added.zip", ZipArchive::CREATE | ZipArchive::OVERWRITE));
var_dump($addArchive->addFile("$workFolder/source-a.txt", 'a.txt'), $addArchive->lastId);
var_dump($addArchive->addFile("$workFolder/source-a.txt", 'part.txt', 2, 3));
var_dump($addArchive->addFile("$workFolder/source-b.log", 'now.log', 0, 0, ZipArchive::FL_OPEN_FILE_NOW));
var_dump($addArchive->addFile("$workFolder/nope.txt", 'nope.txt'));
var_dump($addArchive->replaceFile("$workFolder/source-b.log", 0));
var_dump($addArchive->replaceFile("$workFolder/source-b.log", 99), $addArchive->getStatusString());
$globItems = $addArchive->addGlob("$workFolder/source-*", 0, ['remove_all_path' => true, 'add_path' => 'glob/']);
var_dump(array_map('basename', $globItems));
var_dump($addArchive->addGlob("$workFolder/*.none"), $addArchive->addGlob("$workFolder/*", 0x7fffffff));
$patternItems = $addArchive->addPattern('/\.txt$/', "$workFolder/pattern", ['remove_path' => "$workFolder/pattern", 'add_path' => 'pat/']);
var_dump(array_map('basename', $patternItems));
var_dump($addArchive->addPattern('/nothing/', "$workFolder/pattern"), $addArchive->addPattern('/x/', "$workFolder/missing-folder"));
var_dump($addArchive->addPattern('/bad', "$workFolder/pattern"));
foreach ([
    fn() => $addArchive->addGlob('*', 0, ['remove_path' => '']),
    fn() => $addArchive->addGlob('*', 0, ['add_path' => 5]),
    fn() => $addArchive->addGlob('*', 0, ['flags' => 'x']),
    fn() => $addArchive->addGlob("$workFolder/nomatch*", 0, ['remove_all_path' => 1, 'comp_method' => '8']),
] as $failingCall) {
    try {
        var_dump($failingCall());
    } catch (\Throwable $caughtError) {
        echo get_class($caughtError), ": ", $caughtError->getMessage(), "\n";
    }
}
$progressItems = [];
var_dump($addArchive->registerProgressCallback(0.5, function (float $progressRate) use (&$progressItems) {
    $progressItems[] = $progressRate;
}));
var_dump($addArchive->registerCancelCallback(fn() => 0));
var_dump($addArchive->close(), $progressItems);
var_dump($addArchive->open("$workFolder/added.zip"));
for ($entryIndex = 0; $entryIndex < $addArchive->numFiles; $entryIndex++) {
    var_dump($addArchive->getNameIndex($entryIndex) . '=' . $addArchive->getFromIndex($entryIndex));
}
var_dump($addArchive->addFromString('cancel.txt', 'x'));
var_dump($addArchive->registerCancelCallback(fn() => 1));
var_dump($addArchive->close(), $addArchive->status, $addArchive->getStatusString());

echo "--- include\n";
$includeArchive = new ZipArchive();
$includeArchive->open("$workFolder/include.zip", ZipArchive::CREATE);
$includeArchive->addFromString('lib/value.php', '<?php return [basename(__FILE__), __LINE__, 40 + 2];');
$includeArchive->close();
var_dump(include "zip://$workFolder/include.zip#lib/value.php");

echo "--- procedural\n";
$zipHandle = zip_open($archivePath);
var_dump(get_resource_type($zipHandle));
while (($zipEntry = zip_read($zipHandle)) !== false) {
    var_dump(zip_entry_name($zipEntry), zip_entry_filesize($zipEntry), zip_entry_compressionmethod($zipEntry), zip_entry_open($zipHandle, $zipEntry), zip_entry_read($zipEntry, 4));
    var_dump(zip_entry_compressedsize($zipEntry) > 0, zip_entry_close($zipEntry));
}
zip_close($zipHandle);
var_dump(zip_open("$workFolder/missing.zip"));
try {
    zip_read($zipHandle);
} catch (\TypeError $caughtError) {
    echo $caughtError->getMessage(), "\n";
}
removeTree($workFolder);
