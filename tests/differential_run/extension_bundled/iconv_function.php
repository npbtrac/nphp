<?php
// The iconv extension: conversion, counting, cutting, searching, MIME
// headers and the settings, in several encodings.
$utf8Text = "Grüße, 日本語のテキスト! Ünïcödé";
var_dump(iconv("UTF-8", "ISO-8859-1", "caf\xc3\xa9") === "caf\xe9", iconv("ISO-8859-1", "UTF-8", "caf\xe9"));
var_dump(bin2hex(iconv("UTF-8", "UTF-16BE", "ab€")), bin2hex(iconv("UTF-8", "SJIS", "日本")), iconv("EUC-JP", "UTF-8", "\xc6\xfc\xcb\xdc"));
var_dump(iconv("UTF-8", "ASCII//IGNORE", "a\xffb\xc3\xa9c"), iconv("UTF-8", "ASCII//TRANSLIT", "caf\xc3\xa9 \xe2\x82\xac"), iconv("utf-8", "utf-8//IGNORE", "ok\xe2\x82"));
var_dump(iconv("UTF-8", "ASCII", "caf\xc3\xa9"), iconv("UTF-8", "UTF-8", "a\xffb"), iconv("UTF-8", "UTF-8", "ok\xe2\x82"));
var_dump(iconv("no-such-charset", "UTF-8", "x"), iconv("UTF-8", "ISO-2022-JP", "日本"), iconv("", "", "plain"));

echo "--- strlen and substr\n";
var_dump(iconv_strlen($utf8Text), iconv_strlen(""), iconv_strlen("abc", "ASCII"), iconv_strlen("\xff\xfe", "UTF-8"), iconv_strlen("ab\xe2\x82"));
var_dump(iconv_strlen("日本", "SJIS"), iconv_strlen(iconv("UTF-8", "UTF-16LE", "héllo"), "UTF-16LE"), iconv_strlen("x", "bogus"));
var_dump(iconv_substr($utf8Text, 7, 6), iconv_substr($utf8Text, -6), iconv_substr($utf8Text, 3, -20), iconv_substr("abc", 5), iconv_substr("abc", -10, 2));
var_dump(iconv_substr("abc", 3), iconv_substr("abc", 1, 0), iconv_substr("", 0), iconv_substr("abcdef", 2, null), iconv_substr("a\xffc", 0, 2));
var_dump(bin2hex(iconv_substr(iconv("UTF-8", "UTF-16BE", "日本語"), 1, 1, "UTF-16BE")));

echo "--- strpos and strrpos\n";
var_dump(iconv_strpos($utf8Text, "テキ"), iconv_strpos($utf8Text, "x"), iconv_strpos("aXbXc", "X", 2), iconv_strpos("aXbXc", "X", -2), iconv_strpos("abc", ""));
var_dump(iconv_strpos("aaab", "aab"), iconv_strpos("abababc", "ababc"), iconv_strpos("日本日本", "本", 2), iconv_strpos("abc", "c", 3));
var_dump(iconv_strrpos("aXbXc", "X"), iconv_strrpos("日本日本", "日本"), iconv_strrpos("abc", "z"), iconv_strrpos("abc", ""), iconv_strrpos("aaaa", "aa"));
var_dump(iconv_strpos("a\xffb", "b"), iconv_strrpos("ab", "\xff"));

echo "--- mime encode\n";
var_dump(iconv_mime_encode("Subject", "Grüße aus Köln"));
var_dump(iconv_mime_encode("Subject", "Grüße aus Köln, eine längere Zeile mit vielen Wörtern darin", ["scheme" => "Q"]));
var_dump(iconv_mime_encode("Subject", "日本語のテキストです。とても長い件名を試します。", ["output-charset" => "ISO-2022-JP", "line-length" => 40, "line-break-chars" => "\n"]));
var_dump(iconv_mime_encode("X-Test", "caf\xe9 = 100% _ok_?", ["scheme" => "q", "input-charset" => "ISO-8859-1", "output-charset" => "UTF-8"]));
var_dump(iconv_mime_encode("Subject", "abc", ["line-length" => 10]), iconv_mime_encode("A-Very-Long-Field-Name", "x", ["line-length" => 20]));
var_dump(iconv_mime_encode("Subject", "abc", ["line-break-chars" => 5, "scheme" => "x"]), iconv_mime_encode("", ""));
var_dump(iconv_mime_encode("Subject", "abc", ["output-charset" => "nope"]), iconv_mime_encode("Subject", "a\xff", []));

echo "--- mime decode\n";
var_dump(iconv_mime_decode("Subject: =?UTF-8?B?R3LDvMOfZQ==?= and =?ISO-8859-1?Q?caf=E9_ok?="));
var_dump(iconv_mime_decode("=?UTF-8?Q?a?= =?UTF-8?Q?b?=  c\r\n d"), iconv_mime_decode("no encoded words"), iconv_mime_decode(""));
var_dump(iconv_mime_decode("=?UTF-8?B?w6k=?=x", ICONV_MIME_DECODE_STRICT), iconv_mime_decode("=?UTF-8?B?w6k=?=x"));
var_dump(iconv_mime_decode("Subject: =?bogus?B?eA==?= tail", ICONV_MIME_DECODE_CONTINUE_ON_ERROR), iconv_mime_decode("Subject: =?bogus?B?eA==?= tail"));
var_dump(iconv_mime_decode("=?UTF-8?X?abc?=", 0), iconv_mime_decode("=?UTF-8?X?abc?=", ICONV_MIME_DECODE_CONTINUE_ON_ERROR), iconv_mime_decode("=?UTF-8?B?abc", 2));
var_dump(iconv_mime_decode("=?UTF-8*en?Q?hi?="), iconv_mime_decode("a=b =?UTF-8?Q?x=3?=", 2), iconv_mime_decode("=?UTF-8?Q?=E9?=", 0, "ISO-8859-1") === "\xe9");
var_dump(iconv_mime_decode("bare\rcr"), iconv_mime_decode("x\r\ny: z"), iconv_mime_decode("=?ISO-2022-JP?B?GyRCRnxLXBsoQg==?="));
var_dump(iconv_mime_decode_headers("Subject: =?UTF-8?B?w6k=?=\r\nTo: a@example.com\r\nX-Multi: one\r\nX-Multi: two\r\n\tfolded\r\nX-Multi: three\r\n123: a\r\n123: b\r\nnocolon\r\n"));
var_dump(iconv_mime_decode_headers(""), iconv_mime_decode_headers("Bad: =?UTF-8?B?w6k"), iconv_mime_decode_headers("A:  spaced\r\nB:\tx", ICONV_MIME_DECODE_CONTINUE_ON_ERROR));

echo "--- settings\n";
var_dump(ICONV_IMPL === "glibc" || ICONV_IMPL === "unknown", is_string(ICONV_VERSION), ICONV_MIME_DECODE_STRICT, ICONV_MIME_DECODE_CONTINUE_ON_ERROR);
var_dump(iconv_get_encoding(), iconv_get_encoding("INTERNAL_ENCODING"), iconv_get_encoding("bogus"));
var_dump(iconv_set_encoding("internal_encoding", "ISO-8859-1"), iconv_get_encoding("internal_encoding"), iconv_strlen("caf\xe9"), ini_get("iconv.internal_encoding"));
var_dump(iconv_set_encoding("nothing", "UTF-8"), iconv_set_encoding("input_encoding", str_repeat("x", 64)));
var_dump(ini_set("iconv.internal_encoding", "UTF-8"), ini_set("iconv.output_encoding", str_repeat("y", 70)), iconv_get_encoding("output_encoding"));
ini_set("default_charset", "ISO-8859-1");
ini_set("iconv.internal_encoding", "");
var_dump(iconv_get_encoding("internal_encoding"), iconv_strlen("caf\xe9"));
ini_set("default_charset", "UTF-8");

echo "--- errors\n";
$longName = str_repeat("U", 64);
var_dump(iconv($longName, "UTF-8", "x"), iconv_strlen("x", $longName), iconv_substr("x", 0, 1, $longName), iconv_strpos("x", "x", 0, $longName), iconv_mime_encode("A", "b", ["input-charset" => $longName]));
foreach ([
    fn() => iconv_strpos("abc", "a", -4),
    fn() => iconv_strpos("abc", "a", 4),
    fn() => iconv_strpos("abc", "a", -1, "bogus"),
] as $failingCall) {
    try {
        var_dump($failingCall());
    } catch (ValueError $valueError) {
        echo get_class($valueError), ": ", $valueError->getMessage(), "\n";
    }
}
