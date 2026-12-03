<?php
// The convert.iconv.* stream filters: both name forms, characters cut
// between writes, shift sequences written when the stream closes, and
// the warnings of bad input.
$utf8Text = "Grüße, 日本語のテキスト! Ünïcödé";
var_dump(bin2hex(file_get_contents("php://filter/read=convert.iconv.UTF-8.UTF-16BE/resource=data:,abc%C3%A9")));
var_dump(bin2hex(file_get_contents("php://filter/read=convert.iconv.UTF-8/UTF-16BE/resource=data:,abc%C3%A9")));
var_dump(file_get_contents("php://filter/read=convert.iconv.ISO-8859-1.UTF-8/resource=data:;base64," . base64_encode("caf\xe9")));
var_dump(file_get_contents("php://filter/read=convert.iconv.utf-8.utf-8|string.toupper/resource=data:,mixed%20Case"));

$memoryStream = fopen("php://memory", "w+");
stream_filter_append($memoryStream, "convert.iconv.UTF-8/UTF-16LE", STREAM_FILTER_WRITE);
foreach (str_split($utf8Text, 3) as $textChunk) {
    fwrite($memoryStream, $textChunk);
}
rewind($memoryStream);
var_dump(iconv("UTF-16LE", "UTF-8", stream_get_contents($memoryStream)) === $utf8Text);

$jisStream = fopen("php://memory", "w+");
$jisFilter = stream_filter_append($jisStream, "convert.iconv.UTF-8.ISO-2022-JP", STREAM_FILTER_WRITE);
fwrite($jisStream, "abc日本");
fflush($jisStream);
fwrite($jisStream, "語x");
stream_filter_remove($jisFilter);
rewind($jisStream);
var_dump(bin2hex(stream_get_contents($jisStream)));

$readStream = fopen("php://memory", "w+");
fwrite($readStream, iconv("UTF-8", "UTF-16BE", $utf8Text));
rewind($readStream);
stream_filter_append($readStream, "convert.iconv.UTF-16BE/UTF-8", STREAM_FILTER_READ);
stream_set_chunk_size($readStream, 5);
$readText = "";
while (!feof($readStream)) {
    $readText .= fread($readStream, 7);
}
var_dump($readText === $utf8Text);

$badStream = fopen("php://memory", "w+");
stream_filter_append($badStream, "convert.iconv.UTF-8/ISO-8859-1", STREAM_FILTER_WRITE);
var_dump(fwrite($badStream, "ok \xff bad"), fwrite($badStream, "after"));
$cutStream = fopen("php://memory", "w+");
stream_filter_append($cutStream, "convert.iconv.UTF-8/UTF-16LE", STREAM_FILTER_WRITE);
var_dump(fwrite($cutStream, "end\xe6\x97"), fclose($cutStream));
$asciiStream = fopen("php://memory", "w+");
stream_filter_append($asciiStream, "convert.iconv.UTF-8/ASCII//TRANSLIT", STREAM_FILTER_WRITE);
fwrite($asciiStream, "caf\xc3\xa9");
rewind($asciiStream);
var_dump(stream_get_contents($asciiStream));

$scratchStream = fopen("php://memory", "w+");
var_dump(stream_filter_append($scratchStream, "convert.iconv.no-such/UTF-8"));
var_dump(stream_filter_append($scratchStream, "convert.iconv.UTF-8"));
var_dump(stream_filter_append($scratchStream, "convert.iconv." . str_repeat("x", 70) . "/UTF-8"));
var_dump(in_array("convert.iconv.*", stream_get_filters()));
