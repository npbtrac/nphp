<?php
// What `strtok` keeps between calls (epic 20, story 3): the string it was
// given last, for the whole run.
function next_word()
{
    return strtok(' ');
}

var_dump(strtok('none was given'));
var_dump(strtok('/first/second//third/', '/'));
while (($part = strtok('/')) !== false) {
    var_dump($part);
}
var_dump(strtok('/'), strtok('/'));

var_dump(strtok('one two three four', ' '), next_word(), eval('return strtok(" ");'));
$function_name = 'strtok';
var_dump($function_name(' '), next_word());

// The bytes looked for may change between calls.
var_dump(strtok("a,b;c\td", ','), strtok(';'), strtok("\t"), strtok('x'), strtok('x'));

// The end of the string keeps it; only separators left don't.
var_dump(strtok('end', '-'), strtok('-'), strtok('-'));
var_dump(strtok('end--', '-'), strtok('-'), strtok('-'));
var_dump(strtok('', '-'), strtok('-'));
var_dump(strtok('whole string', ''), strtok(''));
var_dump(strtok('null token', null));

// A change of the variable doesn't change what is kept.
$text = 'kept as it was';
var_dump(strtok($text, ' '));
$text = 'something else';
var_dump(strtok(' '));

function count_words($text)
{
    $word_count = 0;
    for ($word = strtok($text, " \n"); $word !== false; $word = strtok(" \n")) {
        $word_count++;
    }
    return $word_count;
}
for ($round = 0; $round < 3; $round++) {
    echo count_words(" the quick\nbrown  fox $round "), "\n";
}
register_shutdown_function(function () {
    var_dump(strtok(' '));
});
var_dump(strtok('at the end', ' '));
