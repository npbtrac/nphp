<?php
// The zip extension on broken and hostile archives: truncated files,
// garbage, damaged data and forged sizes give PHP's errors, never a
// crash.
$workPath = sys_get_temp_dir() . '/nphp_zip_hostile_archive.zip';
@unlink($workPath);

$zipArchive = new ZipArchive();
$zipArchive->open($workPath, ZipArchive::CREATE);
$zipArchive->addFromString('stored.txt', str_repeat('stored data ', 20));
$zipArchive->setCompressionName('stored.txt', ZipArchive::CM_STORE);
$zipArchive->addFromString('packed.txt', str_repeat('packed data ', 200));
$zipArchive->setArchiveComment('comment');
$zipArchive->close();
$archiveBytes = file_get_contents($workPath);
$archiveLength = strlen($archiveBytes);

function openBytes(string $archiveBytes, int $openFlags = 0, int $readLength = 0): void
{
    global $workPath;
    file_put_contents($workPath, $archiveBytes);
    $zipArchive = new ZipArchive();
    $openResult = $zipArchive->open($workPath, $openFlags);
    if ($openResult !== true) {
        echo "open: ", var_export($openResult, true), "\n";
        return;
    }
    echo "entries: ", $zipArchive->numFiles, "\n";
    for ($entryIndex = 0; $entryIndex < $zipArchive->numFiles; $entryIndex++) {
        // PHP allocates the size an entry claims: a forged one is read
        // with a length.
        $entryText = $zipArchive->getFromIndex($entryIndex, $readLength);
        echo "entry $entryIndex: ", $entryText === false ? 'false' : strlen($entryText), " ", $zipArchive->getStatusString(), "\n";
        $entryStream = $zipArchive->getStreamIndex($entryIndex);
        if ($entryStream !== false) {
            $streamText = stream_get_contents($entryStream);
            echo "stream $entryIndex: ", $streamText === false ? 'false' : strlen($streamText), "\n";
            fclose($entryStream);
        }
    }
    $zipArchive->close();
}

echo "--- intact\n";
openBytes($archiveBytes, ZipArchive::CHECKCONS);

echo "--- truncated\n";
foreach ([0, 4, 22, 30, 100, $archiveLength - 60, $archiveLength - 30, $archiveLength - 22, $archiveLength - 1] as $keptLength) {
    echo "keep $keptLength: ";
    openBytes(substr($archiveBytes, 0, $keptLength));
}

echo "--- garbage\n";
openBytes(str_repeat("\x00", 200));
openBytes("PK\x03\x04" . str_repeat("\xff", 100));
openBytes("PK\x05\x06" . str_repeat("\x00", 18));
openBytes("PK\x05\x06" . str_repeat("\xff", 18));
mt_srand(5);
openBytes(implode('', array_map(fn() => chr(mt_rand(0, 255)), range(1, 500))));

echo "--- damaged data\n";
$storedOffset = strpos($archiveBytes, 'stored data');
$damagedBytes = $archiveBytes;
$damagedBytes[$storedOffset + 3] = 'X';
openBytes($damagedBytes);
openBytes($damagedBytes, ZipArchive::CHECKCONS);
$packedOffset = strpos($archiveBytes, 'packed.txt') + 10;
$damagedBytes = $archiveBytes;
for ($byteIndex = 0; $byteIndex < 8; $byteIndex++) {
    $damagedBytes[$packedOffset + $byteIndex] = chr(ord($damagedBytes[$packedOffset + $byteIndex]) ^ 0x5a);
}
openBytes($damagedBytes);

echo "--- forged sizes\n";
$centralOffset = strrpos($archiveBytes, "PK\x01\x02");
$forgedBytes = $archiveBytes;
// The uncompressed size of the last central directory entry.
$forgedBytes = substr_replace($forgedBytes, "\xff\xff\xff\x7f", $centralOffset + 24, 4);
openBytes($forgedBytes, 0, 100);
openBytes($forgedBytes, ZipArchive::CHECKCONS, 100);
$forgedBytes = substr_replace($archiveBytes, "\xff\xff", strrpos($archiveBytes, "PK\x05\x06") + 10, 2);
openBytes($forgedBytes);
$forgedBytes = substr_replace($archiveBytes, "\xff\xff\x00\x00", strrpos($archiveBytes, "PK\x05\x06") + 16, 4);
openBytes($forgedBytes);

echo "--- wrapper on broken archives\n";
file_put_contents($workPath, substr($archiveBytes, 0, 50));
var_dump(@file_get_contents("zip://$workPath#stored.txt"));
file_put_contents($workPath, $damagedBytes);
var_dump(strlen((string) @file_get_contents("zip://$workPath#packed.txt")));
@unlink($workPath);
