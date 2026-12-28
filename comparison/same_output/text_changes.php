<?php
// The functions that change a string (epic 20, story 4): cut at its ends,
// filled up, repeated, in other letters, wrapped and counted on.
$text_items = ['', 'a', ' both ', "\t\n tabs \0\x0B\r", 'Hello World', "caf\xC3\xA9 \xE9T\xC9", 'xxabcxx', 'a..c', str_repeat('Long Text, ', 9), 42, 1.5, true];
foreach ($text_items as $text) {
    var_dump(trim($text), ltrim($text), rtrim($text), chop($text));
    var_dump(trim($text, 'a..cx'), ltrim($text, 'xH'), rtrim($text, 'x..z '), trim($text, ''));
    var_dump(strtoupper($text), strtolower($text), ucfirst($text), lcfirst($text), ucwords($text), ucwords($text, 'ox'));
    var_dump(strrev($text), str_rot13($text), nl2br($text), str_repeat($text, 3), str_repeat($text, 0));
    var_dump(str_pad($text, 9), str_pad($text, 9, '-='), str_pad($text, 9, '-=', STR_PAD_LEFT), str_pad($text, 10, '-=', STR_PAD_BOTH), str_pad($text, -5));
    var_dump(wordwrap($text, 5), wordwrap($text, 5, "<br>\n", true), wordwrap($text, 0, '|'), wordwrap($text, 7, '-', false));
    var_dump(chunk_split($text), chunk_split($text, 3, '-'), chunk_split($text, 200, ''));
}

// Lists of bytes with ranges that aren't any.
var_dump(trim('abcxyz', 'c..a'), trim('a.b', 'a..'), trim('..a', '..a'), trim("\x80\x90a", "\x80..\xFF"));

// Line ends of every kind.
var_dump(nl2br("one\ntwo\r\nthree\rfour\n\rfive\n\n"), nl2br("a\nb", false));

// The next and the one before.
foreach (['a', 'z', 'Zz', 'zZ9', 'Az', '9', '099', 'a9', str_repeat('z', 40)] as $text) {
    var_dump(str_increment($text));
}
foreach (['b', 'aa', 'AAA', '10', 'Ba', '100', '1A', 'b0', 'zz', '1' . str_repeat('0', 40)] as $text) {
    var_dump(str_decrement($text));
}

// A seed's own order.
mt_srand(7);
var_dump(str_shuffle('abcdefghijklmnopqrstuvwxyz'), str_shuffle('a'), str_shuffle(''), mt_rand(1, 100));
function shuffle_seeded($text)
{
    mt_srand(99);
    for ($round = 0; $round < 3; $round++) {
        $text = str_shuffle($text);
        echo $text, mt_rand(0, 9), "\n";
    }
}
shuffle_seeded('hello world');
$first_letters = count_chars(str_shuffle('unseeded text'), 3);
var_dump($first_letters === count_chars('unseeded text', 3));

// The same call again and again, a result over the string it came from,
// and by a name.
function change_often($text)
{
    for ($round = 0; $round < 4; $round++) {
        $text = strtoupper(trim(" $text$round "));
        $padded_text = str_pad($round, 3, '0', STR_PAD_LEFT);
        echo $text, ' ', $padded_text, ' ', ucfirst("item$round"), "\n";
    }
    return $text;
}
var_dump(change_often('text'));
$function_name = 'str_pad';
var_dump($function_name('5', 3, pad_type: STR_PAD_LEFT), call_user_func('strrev', 'abc'));
var_dump(wordwrap('aaaa bbb', cut_long_words: true, width: 3), trim(characters: 'a', string: 'abca'));
var_dump(eval('return ucwords("in eval") . str_repeat("=", 5);'));

// Every length around the size of a block.
$made_text = '';
for ($length = 0; $length < 40; $length++) {
    echo strtoupper($made_text), strtolower(strtoupper($made_text)), strrev($made_text), str_rot13($made_text), "\n";
    $made_text .= "aZ@[`{\xE1m"[$length % 8];
}

// PHP's deprecations.
var_dump(trim(null), strtoupper(null), str_repeat('a', 2.0));
var_dump(str_repeat('a', 2.5));
