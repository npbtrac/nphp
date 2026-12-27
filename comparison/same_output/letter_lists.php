<?php
// Lists of letters over each other, and short strings compared.
function show_list($given) { $t = count($given) . ':'; foreach ($given as $k => $v) { $t .= $k . '=' . ($v === (string) $v ? 't' : 'n') . $v . ','; } echo $t, "\n"; }
function keep_list($given) { return $given; }
$list = [];
$counted = 'counted ' . rand(3, 3);
for ($turn = 0; $turn < 4; $turn++) {
    foreach ([['a', 'e'], ['e', 'a'], ['a', 'e'], ['A', 'z'], ['z', 'A'], ['a', 'a'], ['b', 'x', 3], ["\x01", "\xfa", 200], ["\xfa", "\x01", 200], ["\x01", "\xfa", 127], ["\x01", "\xfa", 128], ['a', 'p'], ['p', 'a'], ['a', 'e', 2]] as $ends) {
        $list = isset($ends[2]) ? range($ends[0], $ends[1], $ends[2]) : range($ends[0], $ends[1]);
        $other = keep_list($list);
        show_list($list);
        $list = isset($ends[2]) ? range($ends[0], $ends[1], $ends[2]) : range($ends[0], $ends[1]);
        $list[0] = $turn % 2 ? $counted : $turn;
        $list = range($ends[0], $ends[1], $ends[2] ?? 1);
        show_list($list); show_list($other);
    }
    $list = ['x', 'y', $counted]; $list = range('a', 'c'); show_list($list);
    $list = [1, 2, 3]; $list = range('a', 'c'); show_list($list);
    $list = range('a', 'c'); $list = range(1, 3); show_list($list);
    $list = range('a', 'c'); $list[] = 'd'; $list = range('a', 'd'); show_list($list); $list['k'] = 1; $list = range('a', 'e'); show_list($list);
    $list = range(1.5, 3.5); $list = range('a', 'c'); show_list($list);
}
$texts = ['', 'a', 'b', 'ab', 'aB', 'abc', 'abcd', 'abcde', 'abcdef', 'abcdefg', 'abcdefgh', 'abcdefgi', 'abcdefghi', "a\0", "\0", "\0\0", "\xff", 'xbcdefgh'];
$made = []; foreach ($texts as $text) { $made[] = $text . (rand(1, 1) === 2 ? 'x' : ''); }
$line = '';
foreach ($texts as $left) { foreach ($made as $right) { $line .= ($left === $right ? 1 : 0) . ($left == $right ? 1 : 0) . ($left !== $right . '' ? 1 : 0); } $line .= "\n"; }
echo $line;
$word = 'abcab'; $same = 0;
for ($at = -5; $at < 5; $at++) { $letter = $word[$at]; if ($letter === 'abcdefghij'[($at + 5) % 5 % 3]) { $same++; } if ($word[$at] === $word[4 - ($at + 5) % 5]) { $same += 100; } $letter .= 'x'; echo $letter, ' '; }
echo $same, "\n";
