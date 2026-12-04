<?php
function t($label, $callback) { try { $result = $callback(); echo $label, ': '; var_dump($result); } catch (Throwable $e) { echo $label, ': ', get_class($e), ': ', $e->getMessage(), "\n"; } }
t('substr', fn() => [substr("hello", 1), substr("hello", -3, 2), substr("hello", 10), substr("hello", 1, -10), substr("abc", 3), substr("abc", -10, 2), substr("abc", 0, null)]);
t('trim', fn() => [trim("  a b  "), trim("xxaxx", "x"), ltrim("0012", "0"), rtrim("abc\n"), trim("abcdef", "a..c"), trim("[a]", "[]"), chop("a  ")]);
t('trimbad', fn() => trim("abc", "..a"));
t('implode', fn() => [implode(",", [1, 2.5, true, null, "x"]), implode(["a", "b"]), join("-", [])]);
t('implode2', fn() => implode(",", "x"));
t('explode', fn() => [explode(",", "a,b,,c"), explode(",", "a,b,c", 2), explode(",", "a,b,c", -1), explode(",", "a,b,c", 0), explode(",", ""), explode("ab", "xabyabz")]);
t('explode0', fn() => explode("", "a"));
t('strpos', fn() => [strpos("hello", "l"), strpos("hello", "l", 3), strpos("hello", "z"), strpos("hello", "", 2), strpos("hello", "l", -2), stripos("HeLLo", "ll"), strrpos("hello", "l"), strrpos("hello", "l", -3), strripos("HELLO", "l"), strrpos("abcabc", "abc", -3)]);
t('strposbad', fn() => strpos("abc", "a", 5));
t('ord/chr', fn() => [ord(""), ord("A"), chr(65), chr(321), chr(-1)]);
t('pad', fn() => [str_pad("5", 3, "0", STR_PAD_LEFT), str_pad("ab", 7, "xy", STR_PAD_BOTH), str_pad("abc", 2), str_pad("a", 4)]);
t('padbad', fn() => str_pad("a", 5, ""));
t('case', fn() => [ucfirst("hello"), lcfirst("HELLO"), ucwords("hello world-foo bar_baz"), ucwords("hello world-foo", "-"), strrev("abc")]);
t('split', fn() => [str_split("abcdef", 4), str_split(""), chunk_split("abcd", 2, "|")]);
t('wordwrap', fn() => [wordwrap("The quick brown fox", 10, "\n", true), wordwrap("A very long woooooooooooord.", 8, "\n", true), wordwrap("A very long woooooooooooord.", 8), wordwrap("short", 10, "<br>")]);
t('nl2br', fn() => nl2br("a\nb\r\nc\rd"));
t('strtr', fn() => [strtr("Hi all", "ai", "eo"), strtr("Hi all, I said", ["Hi" => "Hello", "said" => "say", "" => "x"]), strtr("abc", [])]);
t('substr_count', fn() => [substr_count("hello hello", "ll"), substr_count("aaa", "aa"), substr_count("hello world", "o", 5)]);
t('substr_replace', fn() => [substr_replace("Hello", "J", 0, 1), substr_replace("Hello", "!!", -1), substr_replace(["abc", "def"], "X", 1, 1), substr_replace("abc", "X", 1, 0)]);
t('substr_compare', fn() => [substr_compare("abcde", "bc", 1, 2), substr_compare("abcde", "BC", 1, 2, true), substr_compare("abcde", "cd", 1, 2)]);
t('spn', fn() => [strspn("42 is the answer", "1234567890"), strcspn("abcd", "cd"), strspn("foo", "o", 1, 2), strcspn("hello", "l", -4)]);
t('strstr', fn() => [strstr("user@example.com", "@"), strstr("user@example.com", "@", true), stristr("HELLO", "ell"), strrchr("a/b/c", "/"), strpbrk("This is a test", "st"), strstr("abc", "x")]);
t('strtok', function() { $out = []; $tok = strtok("This is\tan example\nstring", " \n\t"); while ($tok !== false) { $out[] = $tok; $tok = strtok(" \n\t"); } return $out; });
t('replace', function() { $r = str_replace(["a", "b"], ["b", "c"], "ab", $count); return [$r, $count, str_replace("l", "L", ["hello", "world", 5]), str_ireplace("HELLO", "bye", "hello Hello"), str_replace(["x", "y"], "z", "xyz"), str_replace("", "x", "abc"), str_replace(["a", "b"], ["1"], "abc")]; });
t('slashes', fn() => [addslashes("O'Re\"il\\ly\0"), stripslashes("O\\'Re\\\\x\\0"), addcslashes("foo[bar]\n\x01", 'A..Z'), addcslashes("zoo['.']\n", "z..A"), stripcslashes('a\n\x41\101\\')]);
t('hex', fn() => [bin2hex("abc\xff"), hex2bin("616263"), hex2bin("6g")]);
t('hexodd', fn() => hex2bin("abc"));
t('words', fn() => [str_word_count("Hello fri3nd, you're looking good today!"), str_word_count("Hello fri3nd, you're looking", 1), str_word_count("Hello fri3nd, you're", 2, "àáãç3"), str_word_count("-a- 'b'")]);
t('similar', function() { $n = similar_text("World", "Word", $p); return [$n, $p, similar_text("", ""), levenshtein("kitten", "sitting"), levenshtein("", "abc"), soundex("Robert"), soundex("Tymczak"), soundex("Pfister"), soundex("")]; });
t('count_chars', fn() => [count_chars("abca", 1), count_chars("abca", 3)]);
t('nat', fn() => [strnatcmp("img12.png", "img10.png"), strnatcmp("img2", "img12"), strnatcasecmp("A1", "a01"), strnatcmp("0.5", "0.15"), strnatcmp("", "a"), strnatcmp("a 1", "a  1")]);
t('misc', fn() => [quotemeta("1+1=2?"), utf8_encode("\xe9"), utf8_decode("é€")]);
t('types', fn() => [is_numeric("1e3"), is_numeric(" 12"), is_numeric("12 "), is_numeric("0x1A"), is_numeric("."), intval("12abc"), intval("0x1A", 16), intval("0x1A", 0), intval("012", 0), intval("101", 2), intval(42.9), intval("  -7"), floatval("1.5e3abc"), boolval("0"), strval(1.0), is_iterable([1]), is_countable(new stdClass)]);
t('settype', function() { $a = "12abc"; settype($a, "integer"); $b = 5; settype($b, "array"); $c = 1; settype($c, "string"); $d = [1]; settype($d, "object"); return [$a, $b, $c, $d]; });
// After a number, php-src compares the next characters without skipping
// whitespace (Composer sorts "1.0 || 2.0" before "1.0|2.0").
var_dump(strnatcmp('1.0 || 2.0', '1.0|2.0'), strnatcmp('a 1', 'a1'), strnatcmp('007', '7'), strnatcmp("x\v1", 'x1'), strnatcasecmp('0A', 'a'));
