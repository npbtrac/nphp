<?php
// Grapheme cluster string functions on ASCII and combining sequences.
$text = "noe\u{0308}l cafe\u{0301} na\u{0308}ive";
$emoji = "a\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}b";
var_dump(grapheme_strlen('hello'), grapheme_strlen($text), grapheme_strlen($emoji), grapheme_strlen("a\r\nb"));
var_dump(grapheme_strlen("\xff"), intl_get_error_code(), intl_get_error_message());

var_dump(grapheme_strpos('hello world', 'o'), grapheme_strpos('hello world', 'o', 5), grapheme_strpos('hello', 'z'));
var_dump(grapheme_strpos($text, 'cafe'), grapheme_strpos($text, "e\u{0301}"), grapheme_strpos($text, 'e'));
var_dump(grapheme_strpos($text, 'na', -6), grapheme_strpos('hello', '', 2), grapheme_strpos($text, '', 3));
var_dump(grapheme_stripos('HeLLo', 'll'), grapheme_stripos($text, 'CAFE'), grapheme_stripos('ABC', 'c', -1));
var_dump(grapheme_strrpos('hello hello', 'llo'), grapheme_strrpos('hello hello', 'llo', -3), grapheme_strrpos($text, 'a'));
var_dump(grapheme_strrpos($text, 'a', -3), grapheme_strripos('Hello HELLO', 'hello'), grapheme_strripos($text, 'NA'));
try {
    grapheme_strpos('abc', 'a', 10);
} catch (ValueError $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}
try {
    grapheme_strpos($text, '', 100);
} catch (ValueError $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}
try {
    grapheme_strpos('abc', 'a', 0, "en\0US");
} catch (ValueError $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}

var_dump(grapheme_substr('hello', 1, 3), grapheme_substr('hello', -3), grapheme_substr('hello', 1, -1), grapheme_substr('hello', 10));
var_dump(grapheme_substr($text, 2, 3), grapheme_substr($text, -5), grapheme_substr($text, 0, -6), grapheme_substr($text, 4, 0));
var_dump(grapheme_substr($emoji, 1, 1), grapheme_substr($emoji, -2, 1), grapheme_substr($text, 100), grapheme_substr($text, -100, 2));
var_dump(grapheme_substr($text, 3, -100), grapheme_substr($text, 3, null));
try {
    grapheme_substr('abc', PHP_INT_MAX);
} catch (ValueError $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}

var_dump(grapheme_strstr('user@example.com', '@'), grapheme_strstr('user@example.com', '@', true), grapheme_strstr('abc', 'x'));
var_dump(grapheme_strstr($text, 'cafe'), grapheme_strstr($text, 'cafe', true), grapheme_stristr($text, 'NA'), grapheme_stristr('ABC', 'b', true));

var_dump(grapheme_extract('hello world', 3), grapheme_extract('hello world', 3, GRAPHEME_EXTR_COUNT, 6, $next), $next);
var_dump(grapheme_extract($text, 4, GRAPHEME_EXTR_COUNT, 0, $next), $next);
var_dump(grapheme_extract($text, 4, GRAPHEME_EXTR_MAXBYTES, 0, $next), $next);
var_dump(grapheme_extract($text, 4, GRAPHEME_EXTR_MAXCHARS, 0, $next), $next);
var_dump(grapheme_extract($text, 2, GRAPHEME_EXTR_COUNT, 4, $next), $next);
var_dump(grapheme_extract($text, 2, GRAPHEME_EXTR_COUNT, -4, $next), $next);
var_dump(grapheme_extract('abc', 2, GRAPHEME_EXTR_COUNT, 5), intl_get_error_message());
var_dump(grapheme_extract('abc', 0));
foreach ([[5, -1, 0], [-1, 0, 0]] as [$type, $size, $start]) {
    try {
        grapheme_extract('abc', $size, $type, $start);
    } catch (ValueError $exception) {
        echo get_class($exception), ': ', $exception->getMessage(), "\n";
    }
}
try {
    grapheme_extract('abc', -1);
} catch (ValueError $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}

var_dump(grapheme_str_split('abc'), grapheme_str_split($text, 3), grapheme_str_split($emoji), grapheme_str_split(''));
try {
    grapheme_str_split('abc', 0);
} catch (ValueError $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}

var_dump(grapheme_levenshtein('kitten', 'sitting'), grapheme_levenshtein('', 'abc'), grapheme_levenshtein('abc', ''));
var_dump(grapheme_levenshtein("cafe\u{0301}", 'cafe'), grapheme_levenshtein('abc', 'abd', 2, 3, 4), grapheme_levenshtein($text, $emoji));
try {
    grapheme_levenshtein('a', 'b', 0);
} catch (ValueError $exception) {
    echo get_class($exception), ': ', $exception->getMessage(), "\n";
}
