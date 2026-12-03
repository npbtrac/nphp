<?php
// The zlib extension: one-shot and incremental compression in each
// format, gzip files through gzopen() and compress.zlib://, and the
// zlib.* stream filters.
$sampleText = str_repeat("The quick brown fox jumps over the lazy dog. ", 40) . "Ünïcödé\x00\xff";

echo "--- one shot\n";
foreach ([-1, 0, 1, 6, 9] as $levelValue) {
    var_dump(bin2hex(gzcompress("hello hello hello", $levelValue)), bin2hex(gzdeflate("hello hello hello", $levelValue)));
}
var_dump(bin2hex(gzencode("hello")), bin2hex(gzencode("hello", 9, FORCE_DEFLATE)), bin2hex(gzdeflate("", 6)), bin2hex(gzcompress("")));
var_dump(bin2hex(zlib_encode("abc", ZLIB_ENCODING_RAW)), bin2hex(zlib_encode("abc", ZLIB_ENCODING_GZIP, 1)), bin2hex(zlib_encode("abc", ZLIB_ENCODING_DEFLATE, 9)));
var_dump(gzuncompress(gzcompress($sampleText)) === $sampleText, gzinflate(gzdeflate($sampleText)) === $sampleText, gzdecode(gzencode($sampleText)) === $sampleText);
var_dump(zlib_decode(gzencode("x")), zlib_decode(gzcompress("y")), zlib_decode(gzdeflate("z")), strlen(gzcompress($sampleText, 9)));
var_dump(gzuncompress(gzcompress($sampleText), 10), gzinflate(gzdeflate("abc"), 3), gzinflate(gzdeflate("abcd"), 3), gzdecode(gzencode("abc"), 100));
var_dump(gzuncompress("garbage"), gzinflate("garbage"), gzdecode("garbage"), zlib_decode("garbage"), gzuncompress(""), zlib_decode(""));
var_dump(gzuncompress(substr(gzcompress($sampleText), 0, 20)), gzdecode(gzcompress("x")), gzuncompress(gzencode("x")));
foreach ([
    fn() => gzcompress("x", 10),
    fn() => gzdeflate("x", -2),
    fn() => gzencode("x", 1, 99),
    fn() => zlib_encode("x", 5),
    fn() => zlib_encode("x", ZLIB_ENCODING_RAW, 12),
    fn() => gzinflate("x", -1),
    fn() => zlib_decode("x", -5),
] as $failingCall) {
    try {
        var_dump($failingCall());
    } catch (\Throwable $caughtError) {
        echo get_class($caughtError), ": ", $caughtError->getMessage(), "\n";
    }
}

echo "--- incremental\n";
$deflateContext = deflate_init(ZLIB_ENCODING_GZIP, ["level" => 9]);
$packedText = deflate_add($deflateContext, "first part, ", ZLIB_NO_FLUSH);
$packedText .= deflate_add($deflateContext, "second part, ", ZLIB_SYNC_FLUSH);
$packedText .= deflate_add($deflateContext, "", ZLIB_FINISH);
var_dump(bin2hex($packedText), gzdecode($packedText), get_class($deflateContext));
$inflateContext = inflate_init(ZLIB_ENCODING_GZIP);
$unpackedText = "";
foreach (str_split($packedText, 7) as $packedChunk) {
    $unpackedText .= inflate_add($inflateContext, $packedChunk);
}
var_dump($unpackedText, inflate_get_status($inflateContext), inflate_get_read_len($inflateContext));
var_dump(inflate_add($inflateContext, gzencode("again"), ZLIB_FINISH), inflate_get_status($inflateContext));
foreach ([ZLIB_ENCODING_RAW, ZLIB_ENCODING_DEFLATE] as $encodingValue) {
    $deflateContext = deflate_init($encodingValue, ["window" => 9, "memory" => 1, "strategy" => ZLIB_FILTERED]);
    $packedText = deflate_add($deflateContext, $sampleText, ZLIB_FINISH);
    $inflateContext = inflate_init($encodingValue, ["window" => 9]);
    var_dump(inflate_add($inflateContext, $packedText) === $sampleText, inflate_get_status($inflateContext) === ZLIB_STREAM_END);
}
$dictionaryText = ["quick", "brown", "lazy"];
$deflateContext = deflate_init(ZLIB_ENCODING_DEFLATE, ["dictionary" => $dictionaryText]);
$packedText = deflate_add($deflateContext, "the quick brown dog is lazy", ZLIB_FINISH);
var_dump(bin2hex($packedText));
var_dump(inflate_add(inflate_init(ZLIB_ENCODING_DEFLATE, ["dictionary" => $dictionaryText]), $packedText));
var_dump(inflate_add(inflate_init(ZLIB_ENCODING_DEFLATE), $packedText));
var_dump(inflate_add(inflate_init(ZLIB_ENCODING_DEFLATE, ["dictionary" => "wrong"]), $packedText));
var_dump(inflate_add(inflate_init(ZLIB_ENCODING_RAW), "garbage!"), deflate_add(deflate_init(ZLIB_ENCODING_RAW), ""));
var_dump(inflate_add(inflate_init(ZLIB_ENCODING_DEFLATE), substr(gzcompress("truncated text"), 0, 6), ZLIB_FINISH));
$optionObject = new stdClass();
$optionObject->level = 1;
var_dump(bin2hex(deflate_add(deflate_init(ZLIB_ENCODING_RAW, $optionObject), "object options", ZLIB_FINISH)));
foreach ([
    fn() => deflate_init(99),
    fn() => deflate_init(ZLIB_ENCODING_RAW, ["level" => 10]),
    fn() => deflate_init(ZLIB_ENCODING_RAW, ["memory" => 0]),
    fn() => deflate_init(ZLIB_ENCODING_RAW, ["window" => 7]),
    fn() => deflate_init(ZLIB_ENCODING_RAW, ["strategy" => 9]),
    fn() => deflate_init(ZLIB_ENCODING_RAW, ["dictionary" => 5]),
    fn() => deflate_init(ZLIB_ENCODING_RAW, ["dictionary" => ["ok", ""]]),
    fn() => deflate_init(ZLIB_ENCODING_RAW, ["dictionary" => ["a\0b"]]),
    fn() => deflate_init(ZLIB_ENCODING_RAW, ["window" => 8]),
    fn() => inflate_init(99),
    fn() => inflate_init(ZLIB_ENCODING_RAW, ["window" => 16]),
    fn() => deflate_add(deflate_init(ZLIB_ENCODING_RAW), "x", 99),
    fn() => inflate_add(inflate_init(ZLIB_ENCODING_RAW), "x", -1),
    fn() => clone deflate_init(ZLIB_ENCODING_RAW),
    fn() => serialize(inflate_init(ZLIB_ENCODING_RAW)),
] as $failingCall) {
    try {
        var_dump($failingCall());
    } catch (\Throwable $caughtError) {
        echo get_class($caughtError), ": ", $caughtError->getMessage(), "\n";
    }
}

echo "--- gzip files\n";
$gzipPath = sys_get_temp_dir() . "/nphp_zlib_function.gz";
$gzipFile = gzopen($gzipPath, "wb9");
var_dump(is_resource($gzipFile), gzwrite($gzipFile, "line one\nline two\n"), gzputs($gzipFile, "line three\nfour"), gztell($gzipFile));
var_dump(stream_get_meta_data($gzipFile), fstat($gzipFile), fflush($gzipFile), gzseek($gzipFile, 0, SEEK_END), gzclose($gzipFile));
var_dump(gzdecode(file_get_contents($gzipPath)), gzfile($gzipPath));
$gzipFile = gzopen($gzipPath, "r");
var_dump(gzgets($gzipFile), gzgetc($gzipFile), gzread($gzipFile, 4), gztell($gzipFile), gzeof($gzipFile));
var_dump(gzseek($gzipFile, 2), gzread($gzipFile, 3), gzseek($gzipFile, 3, SEEK_CUR), gzread($gzipFile, 3), gzrewind($gzipFile), gzread($gzipFile, 4));
var_dump(gzpassthru($gzipFile), gzeof($gzipFile), gzread($gzipFile, 10), fflush($gzipFile), gzclose($gzipFile));
echo "\n";
var_dump(readgzfile($gzipPath));
var_dump(file_get_contents("compress.zlib://" . $gzipPath), file("compress.zlib://" . $gzipPath, FILE_IGNORE_NEW_LINES));
var_dump(file_put_contents("compress.zlib://" . $gzipPath, "written through the wrapper"), gzdecode(file_get_contents($gzipPath)));
$gzipFile = fopen("compress.zlib://" . $gzipPath, "r");
var_dump(stream_get_meta_data($gzipFile), fread($gzipFile, 100), feof($gzipFile), flock($gzipFile, LOCK_SH), fclose($gzipFile));
file_put_contents($gzipPath, "plain, not compressed\n");
var_dump(gzfile($gzipPath), file_get_contents("compress.zlib://" . $gzipPath));
var_dump(gzopen($gzipPath, "r+"), fopen("compress.zlib://" . $gzipPath, "w+"), gzopen($gzipPath . ".missing", "r"), fopen("compress.zlib://" . $gzipPath . ".missing", "r"));
var_dump(gzfile($gzipPath . ".missing"), readgzfile($gzipPath . ".missing"), fopen("compress.zlib://php://memory", "r"));
$streamContext = stream_context_create(["zlib" => ["level" => 1]]);
var_dump(file_put_contents("compress.zlib://" . $gzipPath, str_repeat("level one ", 20), 0, $streamContext), strlen(file_get_contents($gzipPath)));
$zlibUrl = "compress.zlib://" . $gzipPath;
var_dump(file_exists($zlibUrl), is_file($zlibUrl), mkdir($zlibUrl), rmdir($zlibUrl), unlink($zlibUrl), rename($zlibUrl, $gzipPath . ".new"));
var_dump(rename($gzipPath, $zlibUrl), chmod($zlibUrl, 0644), touch($zlibUrl, 1), touch($zlibUrl), @stat($zlibUrl), filetype($zlibUrl), opendir($zlibUrl));
var_dump(gzopen("php://output", "w"), filetype($gzipPath . ".missing"));
unlink($gzipPath);
var_dump(in_array("compress.zlib", stream_get_wrappers()), in_array("zlib.*", stream_get_filters()), array_slice(stream_get_filters(), 0, 2));

echo "--- filters\n";
$memoryStream = fopen("php://memory", "w+");
$deflateFilter = stream_filter_append($memoryStream, "zlib.deflate", STREAM_FILTER_WRITE, ["level" => 9, "window" => 15, "memory" => 9]);
fwrite($memoryStream, $sampleText);
stream_filter_remove($deflateFilter);
rewind($memoryStream);
$packedText = stream_get_contents($memoryStream);
var_dump(strlen($packedText), gzinflate($packedText) === $sampleText);
rewind($memoryStream);
stream_filter_append($memoryStream, "zlib.inflate", STREAM_FILTER_READ);
var_dump(stream_get_contents($memoryStream) === $sampleText);
var_dump(file_get_contents("php://filter/read=zlib.deflate/resource=data:,hello%20hello%20hello"));
var_dump(bin2hex(file_get_contents("php://filter/read=zlib.deflate/resource=data:,hello%20hello%20hello")));
var_dump(file_get_contents("php://filter/read=zlib.inflate/resource=data:;base64," . base64_encode(gzdeflate("inflated through php://filter"))));
$gzipStream = fopen("php://memory", "w+");
fwrite($gzipStream, gzencode("gzip through the filter"));
rewind($gzipStream);
stream_filter_append($gzipStream, "zlib.inflate", STREAM_FILTER_READ, ["window" => 31]);
var_dump(fread($gzipStream, 100));
$brokenStream = fopen("php://memory", "w+");
fwrite($brokenStream, "this is not deflate data at all");
rewind($brokenStream);
stream_filter_append($brokenStream, "zlib.inflate", STREAM_FILTER_READ);
var_dump(fread($brokenStream, 100), feof($brokenStream));
$scratchStream = fopen("php://memory", "w+");
var_dump(stream_filter_append($scratchStream, "zlib.deflate", STREAM_FILTER_WRITE, 12) !== false);
var_dump(stream_filter_append($scratchStream, "zlib.deflate", STREAM_FILTER_WRITE, ["window" => 99, "memory" => 0, "level" => -5]) !== false);
var_dump(stream_filter_append($scratchStream, "zlib.deflate", STREAM_FILTER_WRITE, true) !== false);
var_dump(stream_filter_append($scratchStream, "zlib.inflate", STREAM_FILTER_READ, ["window" => 50]) !== false);
var_dump(stream_filter_append($scratchStream, "zlib.unknown"), stream_filter_append($scratchStream, "zlib.deflate", STREAM_FILTER_WRITE, ["window" => 3]));
