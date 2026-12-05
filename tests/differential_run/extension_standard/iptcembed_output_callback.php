<?php
// iptcembed() with spool = 1 writes the image byte by byte: a chunked
// ob_start() callback runs inside the call, for every full chunk.
$jpegBytes = "\xFF\xD8\xFF\xE0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00\xFF\xDA\x00\x02ab\xFF\xD9";
$imagePath = sys_get_temp_dir() . '/nphp_iptcembed_' . getmypid() . '.jpg';
file_put_contents($imagePath, $jpegBytes);
$callbackItems = [];
ob_start(function (string $bufferText, int $phaseFlags) use (&$callbackItems) {
    $callerFrame = debug_backtrace()[1]['function'] ?? '-';
    $callbackItems[] = [bin2hex($bufferText), $phaseFlags, $callerFrame];
    return strtoupper(bin2hex($bufferText));
}, 4);
$embedResult = iptcembed("\x1C\x02\x05\x00\x03abc", $imagePath, 1);
$callbackCount = count($callbackItems);
ob_end_flush();
echo "\n";
var_dump($embedResult, $callbackCount);
var_dump(array_slice($callbackItems, 0, 3));

ob_start(function (string $bufferText) {
    throw new RuntimeException('stop at ' . strlen($bufferText));
}, 8);
try {
    iptcembed("\x1C\x02\x05\x00\x03abc", $imagePath, 1);
} catch (RuntimeException $e) {
    $caughtText = $e->getMessage();
}
ob_end_clean();
var_dump($caughtText ?? null);
unlink($imagePath);
