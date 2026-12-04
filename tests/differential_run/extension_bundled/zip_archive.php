<?php
// The zip extension's ZipArchive: writing, reading, changing and undoing
// entries, comments, attributes, compression, the computed properties,
// and the errors of each method.
$archivePath = sys_get_temp_dir() . '/nphp_zip_archive_test.zip';
@unlink($archivePath);

function showStat(array|false $entryStat): void
{
    if ($entryStat === false) {
        echo "stat: false\n";
        return;
    }
    unset($entryStat['mtime']);
    echo json_encode($entryStat), "\n";
}

echo "--- new archive\n";
$zipArchive = new ZipArchive();
var_dump($zipArchive);
var_dump($zipArchive->open($archivePath, ZipArchive::CREATE));
var_dump(basename($zipArchive->filename), $zipArchive->numFiles, $zipArchive->status, $zipArchive->lastId);
var_dump($zipArchive->addFromString('readme.txt', str_repeat("hello zip\n", 50)));
var_dump($zipArchive->lastId);
var_dump($zipArchive->addFromString('empty.txt', ''));
var_dump($zipArchive->addEmptyDir('folder'));
var_dump($zipArchive->addEmptyDir('second/'));
var_dump($zipArchive->addEmptyDir(''));
var_dump($zipArchive->addFromString('folder/inner.bin', "\x00\x01\x02binary\xff"));
var_dump($zipArchive->addFromString('stored.txt', 'stored content'));
var_dump($zipArchive->setCompressionName('stored.txt', ZipArchive::CM_STORE));
var_dump($zipArchive->setCompressionIndex(0, ZipArchive::CM_DEFLATE, 9));
var_dump($zipArchive->setCompressionName('missing', ZipArchive::CM_STORE));
var_dump($zipArchive->setArchiveComment('archive comment'));
var_dump($zipArchive->setCommentName('readme.txt', 'readme comment'));
var_dump($zipArchive->setCommentIndex(1, 'empty comment'));
var_dump($zipArchive->setCommentIndex(99, 'nothing'));
var_dump($zipArchive->setExternalAttributesName('readme.txt', ZipArchive::OPSYS_UNIX, 0100644 << 16));
var_dump($zipArchive->setExternalAttributesIndex(1, ZipArchive::OPSYS_DOS, 0x20));
var_dump($zipArchive->setMtimeName('readme.txt', mktime(12, 30, 0, 6, 15, 2020)));
var_dump($zipArchive->setMtimeIndex(1, mktime(8, 0, 0, 1, 2, 2010)));
var_dump($zipArchive->addFromString('readme.txt', 'replaced', 0));
var_dump($zipArchive->getStatusString(), $zipArchive->status);
$zipArchive->clearError();
var_dump($zipArchive->getStatusString(), $zipArchive->numFiles, count($zipArchive), $zipArchive->comment);
var_dump($zipArchive->close());
var_dump($zipArchive->filename, $zipArchive->numFiles, $zipArchive->status);

echo "--- read it back\n";
var_dump($zipArchive->open($archivePath, ZipArchive::CHECKCONS));
var_dump($zipArchive->numFiles, $zipArchive->comment, $zipArchive->getArchiveComment(), $zipArchive->getArchiveComment(ZipArchive::FL_UNCHANGED));
for ($entryIndex = 0; $entryIndex < $zipArchive->numFiles; $entryIndex++) {
    showStat($zipArchive->statIndex($entryIndex));
    var_dump($zipArchive->getNameIndex($entryIndex), $zipArchive->getCommentIndex($entryIndex));
}
showStat($zipArchive->statName('readme.txt'));
showStat($zipArchive->statName('README.TXT', ZipArchive::FL_NOCASE));
showStat($zipArchive->statName('inner.bin', ZipArchive::FL_NODIR));
showStat($zipArchive->statName('nothing'));
showStat($zipArchive->statIndex(42));
var_dump($zipArchive->statIndex(0)['mtime'] === mktime(12, 30, 0, 6, 15, 2020));
var_dump($zipArchive->locateName('folder/inner.bin'), $zipArchive->locateName('INNER.BIN', ZipArchive::FL_NOCASE | ZipArchive::FL_NODIR), $zipArchive->locateName('nope'), $zipArchive->locateName(''));
var_dump($zipArchive->getNameIndex(100), $zipArchive->getCommentName('readme.txt'), $zipArchive->getCommentName('nope'));
var_dump(strlen($zipArchive->getFromName('readme.txt')), $zipArchive->getFromName('readme.txt', 9), $zipArchive->getFromName('empty.txt'));
var_dump(bin2hex($zipArchive->getFromName('folder/inner.bin')), $zipArchive->getFromIndex(4, 6), $zipArchive->getFromName('missing'), $zipArchive->getFromIndex(-1));
var_dump($zipArchive->getExternalAttributesName('readme.txt', $operatingSystem, $attributeBits), $operatingSystem, $attributeBits >> 16);
var_dump($zipArchive->getExternalAttributesIndex(1, $operatingSystem, $attributeBits), $operatingSystem, $attributeBits);
var_dump($zipArchive->getExternalAttributesName('nope', $operatingSystem, $attributeBits));
var_dump($zipArchive->getArchiveFlag(ZipArchive::AFL_RDONLY), $zipArchive->getArchiveFlag(ZipArchive::AFL_IS_TORRENTZIP));

echo "--- change and undo\n";
var_dump($zipArchive->renameName('readme.txt', 'renamed.txt'), $zipArchive->getNameIndex(0));
var_dump($zipArchive->renameIndex(1, 'renamed-empty.txt'), $zipArchive->renameIndex(-1, 'x'), $zipArchive->renameName('nope', 'x'));
var_dump($zipArchive->renameName('stored.txt', 'folder/inner.bin'), $zipArchive->getStatusString());
var_dump($zipArchive->unchangeIndex(0), $zipArchive->getNameIndex(0), $zipArchive->unchangeName('renamed-empty.txt'), $zipArchive->getNameIndex(1));
var_dump($zipArchive->deleteName('stored.txt'), $zipArchive->numFiles, $zipArchive->getNameIndex(5), $zipArchive->getNameIndex(5, ZipArchive::FL_UNCHANGED));
var_dump($zipArchive->statName('stored.txt'), $zipArchive->locateName('stored.txt'), $zipArchive->deleteName('nope'), $zipArchive->deleteIndex(-3), $zipArchive->deleteIndex(77));
var_dump($zipArchive->setArchiveComment('changed comment'), $zipArchive->comment, $zipArchive->unchangeArchive(), $zipArchive->comment);
var_dump($zipArchive->deleteIndex(0), $zipArchive->unchangeAll(), $zipArchive->getNameIndex(0), $zipArchive->unchangeIndex(-1), $zipArchive->unchangeName(''));
var_dump($zipArchive->setArchiveFlag(ZipArchive::AFL_WANT_TORRENTZIP, 1), $zipArchive->getArchiveFlag(ZipArchive::AFL_WANT_TORRENTZIP));
var_dump($zipArchive->setArchiveFlag(ZipArchive::AFL_WANT_TORRENTZIP, 0));
var_dump($zipArchive->setPassword(''), $zipArchive->setPassword('secret'));
var_dump($zipArchive->close());

echo "--- errors\n";
$closedArchive = new ZipArchive();
foreach ([
    fn() => $closedArchive->count(),
    fn() => $closedArchive->close(),
    fn() => $closedArchive->statIndex(0),
    fn() => $closedArchive->addFromString('a', 'b'),
    fn() => $closedArchive->getFromName('a'),
    fn() => $closedArchive->extractTo('/tmp'),
    fn() => $closedArchive->open(''),
    fn() => $closedArchive->open("bad\0path"),
    fn() => $closedArchive->statName(''),
    fn() => $closedArchive->getStatusString(),
    fn() => $closedArchive->clearError(),
    fn() => $closedArchive->addFile(''),
    fn() => $closedArchive->replaceFile(__FILE__, -1),
    fn() => $closedArchive->setCommentName('', 'x'),
    fn() => $closedArchive->addGlob(''),
] as $callIndex => $failingCall) {
    try {
        var_dump($failingCall());
    } catch (\Throwable $caughtError) {
        echo $callIndex, ' ', get_class($caughtError), ": ", $caughtError->getMessage(), "\n";
    }
}
var_dump($closedArchive->open($archivePath));
foreach ([
    fn() => $closedArchive->setArchiveComment(str_repeat('x', 70000)),
    fn() => $closedArchive->setCommentIndex(0, str_repeat('x', 70000)),
    fn() => $closedArchive->renameIndex(0, ''),
    fn() => $closedArchive->renameName('readme.txt', ''),
    fn() => $closedArchive->getCommentName(''),
    fn() => $closedArchive->setCompressionName('', 0),
    fn() => $closedArchive->setMtimeName('', 0),
    fn() => $closedArchive->setExternalAttributesName('', 0, 0),
    fn() => $closedArchive->getFromName(''),
    fn() => $closedArchive->getStream(''),
    fn() => $closedArchive->numFiles = 3,
    fn() => $closedArchive->comment = 'x',
    fn() => clone $closedArchive,
] as $callIndex => $failingCall) {
    try {
        var_dump($failingCall());
    } catch (\Throwable $caughtError) {
        echo $callIndex, ' ', get_class($caughtError), ": ", $caughtError->getMessage(), "\n";
    }
}
$closedArchive->close();

echo "--- open failures\n";
$openArchive = new ZipArchive();
var_dump($openArchive->open(sys_get_temp_dir() . '/nphp_zip_missing.zip'), $openArchive->getStatusString());
var_dump($openArchive->open($archivePath, ZipArchive::CREATE | ZipArchive::EXCL), $openArchive->getStatusString());
var_dump($openArchive->open(__FILE__), $openArchive->open(__FILE__, ZipArchive::CHECKCONS));
var_dump($openArchive->open(__DIR__), $openArchive->status);
$emptyPath = sys_get_temp_dir() . '/nphp_zip_empty_file.zip';
file_put_contents($emptyPath, '');
var_dump($openArchive->open($emptyPath));
var_dump($openArchive->numFiles, $openArchive->close(), file_exists($emptyPath));
@unlink($emptyPath);
var_dump($openArchive->open($archivePath, ZipArchive::RDONLY), $openArchive->addFromString('x', 'y'), $openArchive->getStatusString());
var_dump($openArchive->open($archivePath, ZipArchive::OVERWRITE), $openArchive->numFiles);
var_dump($openArchive->close(), file_exists($archivePath));

echo "--- methods supported\n";
var_dump(ZipArchive::isCompressionMethodSupported(ZipArchive::CM_DEFLATE), ZipArchive::isCompressionMethodSupported(ZipArchive::CM_STORE, false));
var_dump(ZipArchive::isEncryptionMethodSupported(ZipArchive::EM_TRAD_PKWARE), ZipArchive::isCompressionMethodSupported(9999));
var_dump(ZipArchive::CREATE, ZipArchive::FL_OPEN_FILE_NOW, ZipArchive::ER_TRUNCATED_ZIP, ZipArchive::LENGTH_UNCHECKED);
var_dump(class_exists('ZipArchive'), in_array('zip', stream_get_wrappers(), true));
@unlink($archivePath);
