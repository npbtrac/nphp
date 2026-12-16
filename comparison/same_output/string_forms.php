<?php
// Strings in every written form (epic 17, story 5): variables inside
// them, heredoc and nowdoc, every escape, and one character of a string,
// with the same bytes and the same warnings as PHP.
$name = "Ann";
$count = 3;
$price = 1.5;
$none = null;
$text = 'abcdef';
echo "$name has {$count} at $price: ${name}${count}$none|\n";
echo "$name$count$price$name", "$name", "{$count}", "\n";
echo "a $ b $1 \$name {$name} { $name} {\$name} \{$name} $$name {$name}}\n";
echo "${'na' . 'me'} {${'name'}} {$$name}|${$name}\n";
echo "\101\60|\x41\x4g\xg\X41|\u{41}\u{1F600}\u{00e9}|\e\v\f|\8\u\q|\1234\400\n";
echo 'single $name \n \' \\ \x41', "\n";
echo <<<TEXT
  Hello $name,
    "{$count}" items \x41 \" \\ \$name
  $text[0]$text[-1]$text[$count]

  done
  TEXT . "!\n";
echo <<<'RAW'
	raw $name {$count} \n
	RAW, "\n", <<<"DQ"
DQ, <<<DQ
DQx
 DQ1
DQ;
echo "\n";

// One character of a string.
echo $text[0], $text[-1], $text[$count], $text["2"], $text[" 1"], $text['-2'], "\n";
echo 'xyz'[1], "a$name"[1], ($text)[2], ($text . 'g')[6], PHP_EOL[0], 'xyz'[1][0][0];
echo "$text[0] $text[-1] $text[$count] $text[01] [$text[2]] $text [0]\n";
echo "{$text[0]}{$text[$count]}{$text[$count - 1]}${text[1]}${text[$count]}\n";
var_dump_like($text[1] === 'b', $text[1] . $text[2] == 'bc', $text[0] <=> $text[1]);
echo "{$name[0]}[0]", strlen_like("\0a\0"), "\n";
function var_dump_like($first, $second, $third) { echo $first, '|', $second, '|', $third, "\n"; }
function strlen_like($text) { $length = 0; while (($text[$length] ?? null) !== null) { $length++; } return $length; }

// Warnings of reading.
echo $text[6], $text[-7], $text[1.7], $text[true], $text[null], $text['1x'], $text['0x1'], "\n";
echo $none[0], $count[0], $price['x'], true[0], $missing[$also_missing], "\n";
echo $text[6] ?? 'none', $text['x'] ?? 'none', $text['1.5'] ?? 'none', $text[1.5] ?? 'none',
    $text['3z'] ?? 'none', $missing[0] ?? 'none', $count[0] ?? 'none', $text[0][0] ?? 'none',
    $text[0][1] ?? 'none', $$name[0] ?? 'none', "\n";

// Writing one.
$copy = $text;
$copy[0] = 'X';
$copy[-1] = 'YZ';
$copy[2] = 5;
echo $copy, $text, "\n";
$copy[9] = '!';
echo $copy, '|', $copy[6] = 'q', '|', $copy, "\n";
$copy[-99] = 'n';
echo $copy['1x'] = 'w', $copy[1.5] = 'v', $copy[true] = 'u', $copy, "\n";
echo ($copy[0] ??= 'z'), ($copy[12] ??= 'z'), $copy, "\n";
$variable_name = 'copy';
$$variable_name[0] = '$';
${'copy'}[1] = $copy[0];
echo $copy, "\n";
$empty = '';
$empty[3] = 'e';
echo "[$empty]", "\n";
$long = "$text$text$text$text$text$text";
$long[30] = '-';
$long_copy = $long;
$long_copy[40] = '+';
echo "$long|$long_copy\n";
for ($index = 0; $index < 6; $index++) { $text[$index] = $text[5 - $index]; }
echo $text, "\n";
$index = 2;
$text[$index] = $index = 4;
$text[$index++] = $text[$index];
echo $text, $index, "\n";
echo eval('return "{$text[0]}$name" . <<<A
 in eval $text[1]
 A;'), "\n";
$multi = "one
$undefined_first two
{$undefined_second}
$text[99]";
echo $multi, "\n";
echo "a$name" . "b{$count}c" . "$text", "\n";
$name = "$name$name"; $name = "$name-$name"; echo $name, "\n";
function change_name() { global_like(); return '+'; }
function global_like() { return 1; }
$callable = 'change_name';
echo "{$callable()}$name{$callable()}{$callable()[0]}\n";
echo @$text[77], @"$undefined_third[3]", "end\n";
echo "
-- parts joined at once
";
function many($a, $b, $c) { return "<$a|$b|$c>"; }
function one($v) { return "n{$v}"; }
$n = NAN; $f = 1.5; $t = true; $z = null; $i = -12; $s = "long string that is over the short size";
echo "$n$u$f$t$z$i$s$v2\n", "$i$i$i$i$i$i$i$i$i$s$s$s$s$i$i$u$i$i$i$i$i$i\n";
for ($k = 0; $k < 30; $k++) { $r = "a{$k}b{$s[$k]}c$s[0]"; $s2 = "$r$r$r$k"; $s2 = "$s2-$s2"; $s2 = "$s2"; echo "$r $s2\n"; }
echo many(1, 2.5, "x"), many($i, 'k', 7), one(5), one("str"), "\n";
$a = "x"; $b = "${a}$a[0]{$a}"; $a = "$a"; $b2 = "$a"; $b2[0] = "Q"; echo $a, $b, $b2, "\n";
$a = "$a$a$a"; $a = "$a and $a and $a"; echo $a, "\n";
echo "line
$q1
$q2 $q3
{$s[99]} $q4
", "$q5{$s[77]}$q6";
$w = "12345678901234567890"; $w = "$w|$w|$w"; for ($k = 100; $k > 0; $k -= 7) { $w2 = "$k$k"; $w2 = "x$k,$w2"; } echo $w, $w2;
function rec($d) { return $d == 0 ? "" : "[$d{$d}" . rec($d - 1) . "]"; } echo rec(5);
echo "$i {$i}", "{$f}{$f}{$f}", "a$z$z$z";
echo "
-- characters compared and written in place
";
function look($t, $k) {
    $r = "";
    if ($t[$k] === 'n') { $r .= "a"; } else { $r .= "b"; }
    if ($t[$k] != 'n') { $r .= "c"; }
    if ('n' == $t[$k]) { $r .= "d"; }
    if ($t[0] === 'n' && $t[-1] !== 'z') { $r .= "e"; }
    if ($t[1] == 'i' || $t[2] == '0') { $r .= "f"; }
    while ($t[$k] === 'n') { $r .= "w"; $k = $k + 1; }
    $r .= $t[0] === 'n' ? "T" : "F";
    if (($t[$k] ?? 'n') === 'n') { $r .= "q"; }
    return $r;
}
echo look("nine", 0), "\n", look("nine", 2), "\n", look("an0z", 1), "\n", look("nnnn", 1), "\n", look("n", 7), "\n", look("nine", -1), "\n", look("nine", "1"), "\n", look("nine", 1.0), "\n", look(5, 0), "\n", look(null, 0), "\n";
function put($t, $k, $v) { $u = $t; $t[$k] = $v; $t[0] = 'A'; $t[-1] = $v; return "$t/$u"; }
echo put("hello", 1, "E"), put("hello", 9, "E"), put("hello", -2, "EX"), put("hello", 2, 7), put("a long string, longer than short ones", 30, "#"), "\n";
$s = "abc"; $q = $s; $s[1] = "X"; $s[2] = $s; $s[0] = $s[1]; echo $s, $q, "\n";
for ($i = 0; $i < 5; $i++) { $s[$i] = $q[$i % 3]; if ($s[$i] === 'b') { $s[$i] = 'B'; } } echo $s, "\n";
if ($zz[0] === 'n') { echo "x"; } else { echo "y"; } if ($q[$zz] === 'a') { echo "x"; }
$m = "0"; if ($m[0] == '0') { echo "zero"; } if ($m[0] == "") { echo "no"; }
