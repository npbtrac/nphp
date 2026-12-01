<?php
var_dump(preg_match('/(\d+)-(\d+)?(x)?/', 'ab 12- cd', $m), $m);
var_dump(preg_match('/(\d+)-(\d+)?(x)?/', 'ab 12- cd', $m, PREG_OFFSET_CAPTURE), $m);
var_dump(preg_match('/(\d+)-(\d+)?(x)?/', 'ab 12- cd', $m, PREG_UNMATCHED_AS_NULL), $m);
var_dump(preg_match('/(?<year>\d{4})-(?<mon>\d\d)(?<x>z)?/', 'on 2024-05!', $m), $m);
var_dump(preg_match('/(?<year>\d{4})-(?<mon>\d\d)(?<x>z)?/', 'on 2024-05!', $m, PREG_OFFSET_CAPTURE|PREG_UNMATCHED_AS_NULL), $m);
var_dump(preg_match('/b/', 'abcb', $m, 0, 2), $m, preg_match('/b/', 'abcb', $m, 0, -1), preg_match('/b/', 'abc', $m, 0, 10), preg_last_error(), preg_last_error_msg());
var_dump(preg_match_all('/(a)(b)?/', 'ab a ab', $m), $m);
var_dump(preg_match_all('/(a)(b)?/', 'ab a ab', $m, PREG_SET_ORDER), $m);
var_dump(preg_match_all('/(?<l>a)(?<r>b)?/', 'ab a', $m, PREG_PATTERN_ORDER|PREG_OFFSET_CAPTURE), $m);
var_dump(preg_match_all('/(?<l>a)(?<r>b)?/', 'ab a', $m, PREG_SET_ORDER|PREG_UNMATCHED_AS_NULL), $m);
var_dump(preg_match_all('//', 'aé', $m), $m, preg_match_all('//u', 'aé', $m), $m);
var_dump(preg_match_all('/x*/', 'axxb', $m, PREG_OFFSET_CAPTURE), $m);
var_dump(preg_match_all('/(*MARK:A)a|(*MARK:B)b/', 'ab', $m), $m);
var_dump(preg_match('/(*MARK:A)a|(*MARK:B)b/', 'b', $m), $m);
var_dump(preg_match_all('/\d/', 'a1b2'));
foreach (['', '  ', 'abc', '/abc', '(abc', '[a]x]', '{a}i', '/a/e', "/a/\0", '/a(/', '/\C/u', '#a#iu', '/a/k'] as $p) { var_dump(@preg_match($p, 'abc')); echo preg_last_error(), "\n"; var_dump(preg_match($p, 'abc')); }
var_dump(preg_match('/./u', "\xff"), preg_last_error(), preg_last_error_msg());
var_dump(preg_match('/./u', "é", $m, 0, 1), preg_last_error_msg());
var_dump(preg_match('/(?:\D+|<\d+>)*[!?]/', 'foobar foobar foobar'), preg_last_error_msg());
ini_set('pcre.backtrack_limit', '10'); var_dump(preg_match('/(a+)+$/', 'aaaaaaaaaaaaaaaaab'), preg_last_error_msg()); ini_set('pcre.backtrack_limit', '1000000');
echo preg_replace('/(\w+) (\w+)/', '$2 ${1}x \2\\\\$1 \$1 $9 ${12', 'hello world foo bar'), "\n";
echo preg_replace('/a/', 'b', 'aaaa', 2, $c), " $c\n";
echo preg_replace('/x*/', '-', 'abc'), "\n", preg_replace('/x*/u', '-', 'aéc'), "\n";
var_dump(preg_replace(['/a/', '/b/'], ['b', 'c'], ['k' => 'ab', 5 => 'zz', 'aa'], -1, $c), $c);
var_dump(preg_replace(['/a/', '/b/'], 'X', 'abc'), preg_replace(['/a/', '/b/'], ['1'], 'abc'));
var_dump(preg_filter(['/\d/', '/[a-z]/'], ['#', '@'], ['1', 'a', '#', 'b2', 'X']));
var_dump(preg_replace('/(/', 'x', 'abc'), preg_replace('/a/', 'x', ['a', 'b']));
try { preg_replace('/a/', ['x'], 'a'); } catch (TypeError $e) { echo $e->getMessage(), "\n"; }
echo preg_replace_callback('/\d+/', fn($m) => $m[0] * 2, 'a1 b22 c333', -1, $c), " $c\n";
echo preg_replace_callback('/(?<n>\d)(x)?/', function ($m) { return json_encode($m); }, '1 2x', -1, $c, PREG_UNMATCHED_AS_NULL|PREG_OFFSET_CAPTURE), "\n";
var_dump(preg_replace_callback(['/a/', '/b/'], fn($m) => strtoupper($m[0]), ['ab', 'bb']));
var_dump(preg_replace_callback_array(['/\d+/' => fn($m) => 'N', '/[a-z]+/' => fn($m) => 'W'], 'abc 123 de', -1, $c), $c);
try { preg_replace_callback_array([1 => 'strtoupper'], 'a'); } catch (TypeError $e) { echo $e->getMessage(), "\n"; }
try { preg_replace_callback_array(['/a/' => 'nope'], 'a'); } catch (TypeError $e) { echo $e->getMessage(), "\n"; }
try { preg_replace_callback('/a/', function () { throw new Exception('boom'); }, 'a'); } catch (Exception $e) { echo $e->getMessage(), ' ', preg_last_error(), "\n"; }
var_dump(preg_split('/[\s,]+/', "a, b  c,d"), preg_split('//', 'abc', -1, PREG_SPLIT_NO_EMPTY), preg_split('/(-)/', 'a-b-c', 2, PREG_SPLIT_DELIM_CAPTURE));
var_dump(preg_split('/(\d)|(x)/', 'a1bxc', -1, PREG_SPLIT_DELIM_CAPTURE|PREG_SPLIT_OFFSET_CAPTURE));
var_dump(preg_split('/ /', 'a b c', 0), preg_split('/ /', 'a b c', -5), preg_split('/x*/', 'ab'), preg_split('/ /', '', -1, PREG_SPLIT_NO_EMPTY), preg_split('//u', 'aé', -1, PREG_SPLIT_NO_EMPTY));
var_dump(preg_quote('Hello.$world [x] #1 a/b'."\0", '/'), preg_quote(''), preg_quote('a', ''));
var_dump(preg_grep('/^\d+$/', ['1', 'a', 'k' => '22', 3.5, 7]), preg_grep('/^\d+$/', ['1', 'a', 'k' => '22'], PREG_GREP_INVERT));
try { preg_match('/a/', 'a', $m, 3); } catch (ValueError $e) { echo $e->getMessage(), "\n"; var_dump($m); }
try { preg_match_all('/a/', 'a', $m, 3); } catch (ValueError $e) { echo $e->getMessage(), "\n"; }
try { preg_match('/a/', 'a', $m, 0, PHP_INT_MIN); } catch (ValueError $e) { echo $e->getMessage(), "\n"; }
var_dump(preg_match('/A/i', 'a'), preg_match('/^b$/m', "a\nb"), preg_match('/a.b/s', "a\nb"), preg_match('/a b/x', 'ab'), preg_match('/b/A', 'ab'), preg_match('/a$/D', "a\n"), preg_match('/a+?/U', 'aaa', $m), $m, preg_match('/\w/u', 'é'), preg_match('/(?<a>x)|(?<a>y)/J', 'y', $m), $m, preg_match('/(a)(b)/n', 'ab', $m), $m);
var_dump(PCRE_VERSION_MAJOR, PREG_SPLIT_OFFSET_CAPTURE);
