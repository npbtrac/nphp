<?php
// mbstring's regular expressions (the mb_ereg*() functions, on Oniguruma):
// matching, replacing, splitting, the search API, options, syntaxes,
// encodings and errors.
function showCall(callable $regexCall): void
{
    try {
        var_dump($regexCall());
    } catch (Throwable $thrownError) {
        echo get_class($thrownError), ': ', $thrownError->getMessage(), "\n";
    }
}

// The Oniguruma version depends on the build (CI's PHP links its own), so only its form is checked.
var_dump((bool) preg_match('/^\d+\.\d+\.\d+$/', MB_ONIGURUMA_VERSION), mb_regex_encoding(), mb_regex_set_options());
$functionNames = get_extension_funcs('mbstring');
var_dump(in_array('mb_ereg', $functionNames), in_array('mb_split', $functionNames), in_array('mb_ereg_search_setpos', $functionNames));

echo "--- mb_ereg\n";
var_dump(mb_ereg('(\d+)-(\d+)', 'tel 123-4567 ok', $matchGroups), $matchGroups);
var_dump(mb_ereg('日(本)(語)?', 'これは日本です', $matchGroups), $matchGroups);
var_dump(mb_ereg('(?<year>\d{4})-(?<month>\d\d)(?<day>-\d\d)?', 'on 2024-05', $matchGroups), $matchGroups);
var_dump(mb_ereg('(?<word>a)|(?<word>b)', 'b', $matchGroups), $matchGroups);
var_dump(mb_ereg('x', 'abc', $matchGroups), $matchGroups);
var_dump(mb_ereg('a()', 'a', $matchGroups), $matchGroups);
var_dump(mb_ereg('ÄBC', 'xäbcx'), mb_eregi('ÄBC', 'xäbcx', $matchGroups), $matchGroups);
var_dump(mb_ereg('^b', "a\nb"), mb_ereg('a.b', "a\nb"), mb_ereg('[[:alpha:]]+', '123ünï', $matchGroups), $matchGroups);
var_dump(mb_ereg('\p{Han}+', 'abc漢字def', $matchGroups), $matchGroups);
showCall(fn () => mb_ereg('', 'abc'));
showCall(fn () => mb_ereg('a(', 'abc'));
showCall(fn () => mb_ereg('a', "\xff"));
showCall(fn () => mb_ereg("\xff", 'a'));
showCall(fn () => mb_ereg('[b-a]', 'a'));
showCall(fn () => mb_ereg('a{2,1}', 'a'));
showCall(fn () => mb_ereg('(?<n>a)\1', 'aa'));
showCall(fn () => mb_ereg('\k<missing>', 'a'));

echo "--- mb_ereg_replace\n";
var_dump(mb_ereg_replace('(\w+) (\w+)', '\2 \1', 'hello world'));
var_dump(mb_ereg_replace('[aeiou]', '', 'education'));
var_dump(mb_ereg_replace('日本', '[\0]', '日本語と日本'));
var_dump(mb_ereg_replace('(?<first>\w)(?<rest>\w*)', '\k<rest>\k\'first\'ay', 'pig latin'));
var_dump(mb_ereg_replace('(a)(b)?', '[\1|\2|\k<1>|\k<01>|\k<2>|\k<9>|\9]', 'ac'));
var_dump(mb_ereg_replace('(?<n>a)', '[\1|\k<1>|\k<n>|\k<x>|\k<]', 'a'));
var_dump(mb_ereg_replace('a', '\\\\1\x\\', 'a'), mb_ereg_replace('a', '\k', 'a'), mb_ereg_replace('a', '\k<>', 'a'));
var_dump(mb_ereg_replace('', '-', 'abc'), mb_ereg_replace('x*', '-', 'abc'), mb_ereg_replace('', '-', ''));
var_dump(mb_ereg_replace('b*', '<\0>', 'abbc'));
var_dump(mb_eregi_replace('straSSe', 'road', 'STRASSE and strasse'));
var_dump(mb_ereg_replace('a', 'b', 'AaA', 'i'), mb_ereg_replace('a.b', 'X', "a\nb a\nb", 'm'), mb_ereg_replace('a.b', 'X', "a\nb", ''));
var_dump(mb_ereg_replace(' a # comment', 'X', 'bab', 'x'), mb_ereg_replace('a+', 'X', 'aaa a', 'l'));
var_dump(mb_ereg_replace('a', 'b', "\xff"), mb_ereg_replace('(', 'b', 'a'));
showCall(fn () => mb_ereg_replace('a', 'b', 'a', 'e'));
showCall(fn () => mb_ereg_replace('a', 'b', 'a', 'iq'));
showCall(fn () => mb_eregi_replace('a', 'b', 'A', ''));

echo "--- mb_ereg_replace_callback\n";
var_dump(mb_ereg_replace_callback('(\d+)', fn ($groupItems) => $groupItems[1] * 2, 'a1 b22 c333'));
var_dump(mb_ereg_replace_callback('(a)|(b)', fn ($groupItems) => json_encode($groupItems), 'ab'));
var_dump(mb_ereg_replace_callback('(?<v>[aeiou])', fn ($groupItems) => strtoupper($groupItems['v']), 'banana'));
var_dump(mb_ereg_replace_callback('ä', fn ($groupItems) => null, 'xäy'), mb_ereg_replace_callback('', fn ($groupItems) => '|', 'ab'));
showCall(fn () => mb_ereg_replace_callback('a', function ($groupItems) {
    throw new RuntimeException('stop');
}, 'aa'));
showCall(fn () => mb_ereg_replace_callback('a', 'no_such_function', 'a'));

echo "--- mb_split\n";
var_dump(mb_split(',\s*', 'a, b,c,  d'), mb_split(',', 'a,b,c', 2), mb_split(',', 'a,b,c', 0), mb_split(',', 'a,b,c', -5));
var_dump(mb_split('、', '日本、中国、韓国'), mb_split('x', ''), mb_split(',', ','), mb_split('', 'abc'), mb_split('b*', 'abbc'));
var_dump(mb_split('\s', "a b\tc\nd", 3), mb_split('[-/]', '2024-05/06'), mb_split('\d', "\xff"));
showCall(fn () => mb_split('(', 'a'));

echo "--- mb_ereg_match\n";
var_dump(mb_ereg_match('a', 'abc'), mb_ereg_match('b', 'abc'), mb_ereg_match('.*b', 'abc'), mb_ereg_match('A', 'abc', 'i'));
var_dump(mb_ereg_match('[0-9]+$', '123'), mb_ereg_match('a', "\xff"), mb_ereg_match('(', 'a'));
showCall(fn () => mb_ereg_match('a', 'a', 'y'));

echo "--- options and syntaxes\n";
var_dump(mb_regex_set_options('i'), mb_regex_set_options(), mb_ereg('ABC', 'abc'));
var_dump(mb_regex_set_options('mxz'), mb_regex_set_options('ilnsjd'), mb_regex_set_options('pg'), mb_regex_set_options('u'), mb_regex_set_options('c'), mb_regex_set_options('b'), mb_regex_set_options('r'), mb_regex_set_options('msr'));
var_dump(mb_regex_set_options(''), mb_regex_set_options('pr'));
showCall(fn () => mb_regex_set_options('q'));
showCall(fn () => mb_regex_set_options('e'));
var_dump(mb_regex_set_options());
var_dump(mb_ereg_replace('a+', 'X', 'caaat', 'z'), mb_ereg_replace('a\{2\}', 'X', 'caaat', 'b'), mb_ereg_replace('(a|t)', 'X', 'cat', 'd'));
var_dump(mb_ereg_replace('a\|t', 'X', 'cat', 'g'), mb_ereg_replace('a\|t', 'X', 'cat', 'c'), mb_ereg_replace('(?<x>a)', '\k<x>!', 'cat', 'j'), mb_ereg_replace('a', 'X', 'cat', 'u'));

echo "--- the search API\n";
showCall(fn () => mb_ereg_search_getregs());
var_dump(mb_ereg_search_getpos());
showCall(fn () => mb_ereg_search());
var_dump(mb_ereg_search_init('日本語の文章と英語の text と 123', '\w+'));
while ($matchPosition = mb_ereg_search_pos()) {
    echo json_encode($matchPosition), ' ', json_encode(mb_ereg_search_getregs()), ' ', mb_ereg_search_getpos(), "\n";
}
var_dump(mb_ereg_search_getpos(), mb_ereg_search_getregs());
var_dump(mb_ereg_search_setpos(0), mb_ereg_search('\d+'), mb_ereg_search_getregs(), mb_ereg_search_getpos());
var_dump(mb_ereg_search_setpos(-3), mb_ereg_search_getpos(), mb_ereg_search_regs('(?<digit>\d)(x)?'), mb_ereg_search_regs(), mb_ereg_search_regs());
showCall(fn () => mb_ereg_search_setpos(1000));
showCall(fn () => mb_ereg_search_setpos(-1000));
var_dump(mb_ereg_search_init('abcabc'), mb_ereg_search_pos('b'), mb_ereg_search_pos(), mb_ereg_search_pos(), mb_ereg_search_getpos());
var_dump(mb_ereg_search_init('ABC', 'b', 'i'), mb_ereg_search(), mb_ereg_search_getregs());
var_dump(mb_ereg_search_init("ok\xff"), mb_ereg_search_getpos(), mb_ereg_search('o'));
showCall(fn () => mb_ereg_search_init('abc', ''));
showCall(fn () => mb_ereg_search_init('abc', '('));
var_dump(mb_ereg_search_getregs());
showCall(fn () => mb_ereg_search());
showCall(fn () => mb_ereg_search_init('abc', 'b', 'q'));
var_dump(mb_ereg_search_regs());
showCall(fn () => mb_ereg_search('c', 'zq'));
var_dump(mb_ereg_search_getregs());
var_dump(mb_ereg_search_init('aaa', 'a'), mb_ereg_search(), mb_ereg_search_pos('(', ''), mb_ereg_search_getregs());

echo "--- encodings\n";
var_dump(mb_regex_encoding('EUC-JP'), mb_regex_encoding());
$eucText = mb_convert_encoding('日本語のテキスト', 'EUC-JP', 'UTF-8');
var_dump(mb_ereg(mb_convert_encoding('(テ.)', 'EUC-JP', 'UTF-8'), $eucText, $matchGroups), bin2hex($matchGroups[1]));
var_dump(bin2hex(mb_ereg_replace(mb_convert_encoding('語', 'EUC-JP', 'UTF-8'), 'X', $eucText)));
var_dump(count(mb_split(mb_convert_encoding('の', 'EUC-JP', 'UTF-8'), $eucText)));
showCall(fn () => mb_ereg('日本', $eucText));
var_dump(mb_regex_encoding('sjis-win'), mb_regex_encoding());
$sjisText = mb_convert_encoding('表示ソフト', 'SJIS', 'UTF-8');
var_dump(mb_ereg(mb_convert_encoding('ソ', 'SJIS', 'UTF-8'), $sjisText, $matchGroups), bin2hex($matchGroups[0]));
var_dump(bin2hex(mb_ereg_replace('\\\\', '/', "\x95\x5c\\x")), bin2hex(mb_ereg_replace('x', '\0\\', "x\x95\x5c")));
var_dump(mb_regex_encoding('ASCII'), mb_regex_encoding(), mb_ereg('[a-z]+', 'ABCdef', $matchGroups), $matchGroups, mb_ereg('a', "\xe9"));
var_dump(mb_regex_encoding('ISO-8859-1'), mb_eregi("\xe9", "\xc9"), mb_regex_encoding());
var_dump(mb_regex_encoding('UTF-16LE'), mb_ereg("b\0", "a\0b\0", $matchGroups), $matchGroups, mb_regex_encoding());
var_dump(mb_regex_encoding('UCS-4'), mb_regex_encoding(), mb_regex_encoding('EUC-KR'), mb_regex_encoding(), mb_regex_encoding('BIG5'), mb_regex_encoding(), mb_regex_encoding('KOI8-R'), mb_regex_encoding());
showCall(fn () => mb_regex_encoding('KOI8'));
showCall(fn () => mb_regex_encoding('no-such'));
showCall(fn () => mb_regex_encoding(''));
showCall(fn () => mb_regex_encoding("UTF-8\0junk"));
var_dump(mb_regex_encoding('utf8'), mb_regex_encoding());

echo "--- the internal encoding setting\n";
var_dump(@ini_set('mbstring.internal_encoding', 'EUC-JP'), mb_regex_encoding());
var_dump(@ini_set('mbstring.internal_encoding', 'UTF-8'), mb_regex_encoding());
var_dump(mb_regex_encoding('SJIS'), mb_internal_encoding('EUC-JP'), mb_regex_encoding());
var_dump(ini_set('default_charset', 'ISO-8859-1'), mb_regex_encoding());
