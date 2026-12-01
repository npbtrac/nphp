<?php
function t($label, $callback) { try { $result = $callback(); echo $label, ': ', var_export($result, true), "\n"; } catch (Throwable $e) { echo $label, ': ', get_class($e), ': ', $e->getMessage(), "\n"; } }
t('pack', fn() => array_map('bin2hex', [pack("nvc*", 0x1234, 0x5678, 65, 66), pack("NV", 1, 2), pack("a4A4Z4", "ab", "cd", "efghij"), pack("a*Z*", "xy", "z"), pack("H*h4", "abc1", "1234"), pack("J P q", 1, 2, -1), pack("x3X2@6", ), pack("e E g G", 1.5, 1.5, 0.25, 0.25), pack("C3", 256, -1, 65)]));
t('pack few', fn() => pack("n2", 1));
t('pack unk', fn() => pack("y", 1));
t('pack unused', fn() => pack("n", 1, 2));
t('unpack', fn() => [unpack("nfirst/vsecond", "\x12\x34\x78\x56"), unpack("C*", "abc"), unpack("c2chars/nint", "\xff\x01\x00\x10"), unpack("a3x/A5y/Z5z", "ab\0cd  \0ef\0gh"), unpack("H*", "\xab\xcd"), unpack("h3", "\xab\xcd"), unpack("N", "\x00\x00\x01\x00"), unpack("q", pack("q", -5)), unpack("e", pack("e", 2.5)), unpack("@1/C", "ab"), unpack("C", "ab", 1)]);
t('unpack short', fn() => unpack("N", "ab"));
t('unpack bad', fn() => unpack("y", "ab"));
t('csv', fn() => [str_getcsv('a,b,"c,d","e ""q"" f",,g', escape: "\\"), str_getcsv("x;y", ";", '"', ""), str_getcsv("", escape: ""), str_getcsv(" a , \"b\" ,c\n", escape: ""), str_getcsv('"unterminated,x', escape: ""), str_getcsv('a,"b\"c",d', escape: "\\"), str_getcsv("one")]);
t('csvbad', fn() => str_getcsv("a", "ab"));
t('sscanf', fn() => [sscanf("age: 25 name: Bob", "age: %d name: %s"), sscanf("12 apples", "%d %s %s"), sscanf("0x1A 077 -5", "%x %o %d"), sscanf("abc123", "%[a-z]%d"), sscanf("3.14 rest", "%f %s"), sscanf("", "%d"), sscanf("2024-01-15", "%4d-%2d-%2d"), sscanf("hello", "%2c"), sscanf("a b", "%s%n")]);
t('sscanfvars', function() { $n = sscanf("10 20", "%d %d", $a, $b); return [$n, $a, $b]; });
