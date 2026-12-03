<?php
// The mbstring extension: measuring, searching, cutting, case, width,
// conversion, detection and the settings, in several encodings.
$utf8Text = "Grüße, 日本語のテキスト! Ünïcödé";
var_dump(mb_strlen($utf8Text), mb_strlen("\xff\xfe abc"), mb_strlen("abc", "UTF-16LE"), mb_strlen("日本", "SJIS"));
var_dump(mb_substr($utf8Text, 7, 6), mb_substr($utf8Text, -6), mb_substr($utf8Text, 3, -20), mb_substr("abc", 5), mb_substr("abc", -10, 2));
var_dump(mb_strcut($utf8Text, 1, 7), mb_strcut("日本語", -4), mb_strcut("abc", 0, -1), mb_strcut("ab", 9));
var_dump(mb_strpos($utf8Text, "テキ"), mb_strpos($utf8Text, "x"), mb_strpos("aXbXc", "X", -2), mb_strrpos("aXbXc", "X"), mb_strrpos("aXbXc", "X", -3));
var_dump(mb_stripos("ÄÖÜ äöü", "öü"), mb_strripos("ÄÖÜ äöü", "ÖÜ"), mb_stripos("Straße", "SS"), mb_strpos("", ""));
var_dump(mb_strstr("user@example.com", "@"), mb_strstr("user@example.com", "@", true), mb_strrchr("a/b/c", "/"), mb_stristr("ÀBC", "bc"), mb_strrichr("xAyAz", "a", true), mb_strstr("abc", "z"));
var_dump(mb_substr_count("ababab", "aba"), mb_substr_count("日本日本", "本"), mb_substr_count("aaa", "a", "UTF-16"));
var_dump(mb_str_split("añb€c"), mb_str_split("abcdef", 4), mb_str_split("", 2), mb_str_split("日本語", 2, "UTF-8"), mb_str_split("\x00a\x00b", 1, "UTF-16BE"));

echo "--- case\n";
var_dump(mb_strtoupper("straße ǆ ﬁ"), mb_strtolower("ÀÉÎ İSTANBUL"), mb_convert_case("hello wORLD o'neil", MB_CASE_TITLE));
var_dump(mb_convert_case("ﬃ", MB_CASE_UPPER_SIMPLE), mb_convert_case("Straße", MB_CASE_FOLD), mb_convert_case("Straße", MB_CASE_FOLD_SIMPLE), mb_convert_case("ǆemal", MB_CASE_TITLE_SIMPLE));
var_dump(mb_ucfirst("élan vital"), mb_lcfirst("ÉLAN"), mb_ucfirst(""), mb_lcfirst("abc"));

echo "--- width and trim\n";
var_dump(mb_strwidth("日本語abc"), mb_strwidth("ｱｲｳ"), mb_strimwidth("Hello World", 0, 8, "..."), mb_strimwidth("日本語テキスト", 0, 7, "…"), mb_strimwidth("short", 0, 10, "..."), mb_strimwidth("Hello", 1, 3));
var_dump(mb_trim("\u{3000} 全角 \u{3000}"), mb_ltrim("xxhixx", "x"), mb_rtrim("hi日日", "日"), mb_trim("--a--", "-"), mb_trim("abc", ""));
var_dump(mb_str_pad("日本", 6, "ab"), mb_str_pad("日本", 7, "★", STR_PAD_LEFT), mb_str_pad("x", 6, "ab", STR_PAD_BOTH), mb_str_pad("long", 2));

echo "--- conversion\n";
var_dump(bin2hex(mb_convert_encoding("Grüße", "ISO-8859-1", "UTF-8")), mb_convert_encoding("caf\xe9", "UTF-8", "ISO-8859-1"));
var_dump(bin2hex(mb_convert_encoding("日本語", "SJIS", "UTF-8")), bin2hex(mb_convert_encoding("日本語", "EUC-JP")), bin2hex(mb_convert_encoding("ab", "UTF-16")));
var_dump(mb_convert_encoding("caf\xe9", "UTF-8", "ASCII, UTF-8, ISO-8859-1"), mb_convert_encoding("\xe9t\xe9", "UTF-8", ["UTF-8", "Windows-1252"]));
var_dump(mb_convert_encoding(["k\xe9y" => "v\xe9l", 5 => ["n\xe9st"], "n" => 1.5], "UTF-8", "ISO-8859-1"));
var_dump(mb_convert_encoding("€uro", "ASCII"), mb_convert_encoding("a\xffb", "UTF-8", "UTF-8"));
var_dump(mb_scrub("ok\xe2\x82"), mb_check_encoding("日本", "UTF-8"), mb_check_encoding("\xc3\x28", "UTF-8"), mb_check_encoding(["a" => "b", "c" => ["\xff"]]), mb_check_encoding("\x82\xa0", "SJIS"));
var_dump(mb_ord("€"), mb_ord("\xff"), mb_ord("A", "UTF-16BE"), mb_chr(0x1F600), mb_chr(0xD800), mb_chr(65, "UTF-16LE"), mb_chr(0x3042, "SJIS"));

echo "--- detection\n";
var_dump(mb_detect_encoding("plain ascii"), mb_detect_encoding("caf\xc3\xa9"), mb_detect_encoding("caf\xe9", "ASCII,UTF-8,ISO-8859-1"));
var_dump(mb_detect_encoding("\x93\xfa\x96\x7b", ["UTF-8", "SJIS", "EUC-JP"]), mb_detect_encoding("\xff\xfe", "UTF-8", true), mb_detect_encoding("\xff", ["UTF-8", "ISO-8859-1"], false));
var_dump(mb_detect_encoding("abc", mb_list_encodings()), mb_detect_encoding("x", ["BASE64"]));
var_dump(mb_preferred_mime_name("sjis-win"), mb_preferred_mime_name("utf8"), mb_encoding_aliases("ASCII"), in_array("UTF-8", mb_list_encodings()));

echo "--- settings\n";
var_dump(mb_internal_encoding(), mb_internal_encoding("ISO-8859-1"), mb_internal_encoding(), mb_strlen("caf\xe9"));
mb_internal_encoding("UTF-8");
var_dump(mb_substitute_character(), mb_convert_encoding("日", "ASCII"));
var_dump(mb_substitute_character(0x2A), mb_convert_encoding("日", "ASCII"), mb_substitute_character("none"), mb_convert_encoding("a日b", "ASCII"));
var_dump(mb_substitute_character("long"), mb_convert_encoding("a日b", "ASCII"), mb_substitute_character("entity"), mb_convert_encoding("a日b", "ASCII"), mb_substitute_character());
mb_substitute_character(0x3F);
var_dump(mb_language(), mb_language("Japanese"), mb_language(), mb_detect_order(), mb_detect_order("UTF-8, ASCII"), mb_detect_order(), mb_detect_order(["auto"]), mb_detect_order());
var_dump(mb_http_output(), mb_http_input(), mb_http_input("I"), mb_http_input("L"));
var_dump(ini_get("mbstring.language"), ini_set("mbstring.language", "nowhere"), ini_get("mbstring.language"));
mb_language("neutral");

echo "--- other forms\n";
var_dump(mb_encode_mimeheader("Grüße aus Köln"), mb_encode_mimeheader("plain"), mb_encode_mimeheader("日本語", "ISO-2022-JP", "B"), mb_encode_mimeheader("Grüße", "UTF-8", "Q"));
var_dump(mb_decode_mimeheader("=?UTF-8?B?R3LDvMOfZQ==?= and =?ISO-8859-1?Q?caf=E9?="), mb_decode_mimeheader("no encoded words"));
var_dump(mb_convert_kana("ｱｲｳｶﾞ abc １２３", "KVa"), mb_convert_kana("あいう", "C"), mb_convert_kana("ＡＢＣ", "r"), mb_convert_kana("ｱｲｳ"));
var_dump(mb_encode_numericentity("aé日", [0x80, 0x10FFFF, 0, 0x1FFFFF], "UTF-8"), mb_encode_numericentity("é", [0x80, 0xFF, 0, 0xFF], "UTF-8", true));
var_dump(mb_decode_numericentity("&#233;&#x65E5;&#99999999999;&#;x", [0x0, 0x10FFFF, 0, 0x1FFFFF], "UTF-8"), mb_decode_numericentity("&#65;", ["0", "255", "0", "255"]));
$latinText = "caf\xe9";
$latinItems = ["one" => "\xe9t\xe9", "two" => ["\xe0 bient\xf4t"]];
var_dump(mb_convert_variables("UTF-8", "ISO-8859-1", $latinText, $latinItems), $latinText, $latinItems);
$mixedText = "na\xc3\xafve";
var_dump(mb_convert_variables("ISO-8859-1", "ASCII,UTF-8", $mixedText), bin2hex($mixedText));

echo "--- errors\n";
foreach ([
    fn() => mb_strlen("x", "no-such-encoding"),
    fn() => mb_strpos("abc", "b", 10),
    fn() => mb_substr_count("abc", ""),
    fn() => mb_str_split("abc", 0),
    fn() => mb_convert_case("x", 99),
    fn() => mb_strimwidth("abc", 9, 1),
    fn() => mb_str_pad("x", 5, ""),
    fn() => mb_str_pad("x", 5, " ", 7),
    fn() => mb_ord(""),
    fn() => mb_ord("x", "BASE64"),
    fn() => mb_chr(65, "UTF-7"),
    fn() => mb_substitute_character("bogus"),
    fn() => mb_substitute_character(0xD800),
    fn() => mb_detect_order("UTF-8, nope"),
    fn() => mb_detect_order([]),
    fn() => mb_convert_encoding("x", "UTF-8", []),
    fn() => mb_convert_encoding("x", "UTF-8", "bad-one"),
    fn() => mb_language("Klingon"),
    fn() => mb_http_input("Z"),
    fn() => mb_convert_kana("x", "Hh"),
    fn() => mb_convert_kana("x", "Q"),
    fn() => mb_encode_numericentity("x", [1, 2, 3]),
    fn() => mb_encode_mimeheader("x", "BASE64"),
    fn() => mb_preferred_mime_name("nonsense"),
    fn() => mb_internal_encoding("nonsense"),
] as $failingCall) {
    try {
        var_dump($failingCall());
    } catch (ValueError $valueError) {
        echo get_class($valueError), ": ", $valueError->getMessage(), "\n";
    }
}
var_dump(mb_strlen("x", "BASE64"), mb_strlen("x", "base64"), mb_preferred_mime_name("pass"));
