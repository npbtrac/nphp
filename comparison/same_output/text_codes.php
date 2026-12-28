<?php
// How alike strings are, how they sound, and what is left without tags
// (epic 20, story 4).
$word_items = ['', 'a', 'World', 'Word', 'Thumb', 'Knight', 'Schmidt', 'Xylophone', 'Physics', 'WHITE night', 'school', 'bough', 'Wright', 'science', 'judge', "caf\xC3\xA9", '123', 'The quick brown fox', str_repeat('kitten sitting ', 6)];
foreach ($word_items as $word_index => $word_text) {
    var_dump(soundex($word_text), metaphone($word_text), metaphone($word_text, 2));
    $other_text = $word_items[($word_index * 7 + 3) % count($word_items)];
    var_dump(similar_text($word_text, $other_text), similar_text($word_text, $other_text, $alike_percent), $alike_percent);
    var_dump(levenshtein($word_text, $other_text), levenshtein($word_text, $other_text, 2, 3, 4), levenshtein($word_text, $other_text, 1, 0, 1));
}

$tag_items = ['<p>Hi <b>you</b><!-- a > b --> <br/>x</p>', '<a href="x>y">link</a> 1 < 2 > 1', "<?php echo '<b>'; ?>after<?xml v ?>", '<', 'a<b', '<b', "nul\0byte<i>", '<<b>>x', '<!-- open', '<a title=\'">\'>q</a>', '5 <6', '</b >end'];
foreach ($tag_items as $tag_text) {
    var_dump(strip_tags($tag_text), strip_tags($tag_text, '<b><br>'), strip_tags($tag_text, ['a', 'p']), strip_tags($tag_text, ''));
}

foreach (['', 'plain text', "\xE0\xE1 (abc) \xE5\xE6 def\n\xF0 12", "\xE0\xE1\xE2 \xE3\xE4", "1 \xE0 [x] \xE1."] as $hebrew_text) {
    var_dump(bytes_of(hebrev($hebrew_text)), bytes_of(hebrev($hebrew_text, 4)));
}
function bytes_of($text)
{
    $byte_text = '';
    for ($index = 0; $index < strlen($text); $index++) {
        $byte_text .= ord($text[$index]) . ' ';
    }
    return $byte_text;
}
function measure_often($text)
{
    $total = 0;
    for ($round = 0; $round < 5; $round++) {
        $total += levenshtein("$text$round", 'item3') + similar_text($text, "item $round", $percent) + $percent;
    }
    return $total;
}
var_dump(measure_often('items'), soundex(...)('Robert'), eval('return metaphone("Thompson");'));
