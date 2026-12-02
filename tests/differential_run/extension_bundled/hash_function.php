<?php
function t($label, $callback) { try { $result = $callback(); echo $label, ': ', var_export($result, true), "\n"; } catch (Throwable $e) { echo $label, ': ', get_class($e), ': ', $e->getMessage(), "\n"; } }
$skip = ["snefru", "snefru256", "tiger128,4", "tiger160,4", "tiger192,4"];
foreach (hash_algos() as $a) { if (in_array($a, $skip) || str_starts_with($a, "haval")) continue; echo $a, " ", hash($a, "The quick brown fox jumps over the lazy dog"), " ", hash($a, ""), " ", hash($a, str_repeat("abcdefgh", 37)), "\n"; }
foreach (["md5", "sha1", "sha256", "sha512", "sha3-256", "whirlpool", "ripemd160", "tiger192,3", "gost"] as $a) echo $a, " hmac ", hash_hmac($a, "data", "key"), " ", hash_hmac($a, "data", str_repeat("k", 200)), "\n";
echo hash("murmur3a", "abc", false, ["seed" => 42]), " ", hash("xxh64", "abc", false, ["seed" => 42]), " ", hash("xxh3", "abc", false, ["seed" => 42]), " ", hash("murmur3f", "abcdefghijklmnopq", false, ["seed" => 7]), " ", hash("murmur3c", "abcdefghijklmnopqrs"), "\n";
$c = hash_init("sha256"); hash_update($c, "The quick "); $d = hash_copy($c); hash_update($c, "brown fox"); echo hash_final($c), " ", hash_final($d), "\n";
$h = hash_init("sha1", HASH_HMAC, "secret"); hash_update($h, "message"); echo hash_final($h), " ", hash_hmac("sha1", "message", "secret"), "\n";
$cc = hash_init("crc32b"); hash_update($cc, "ab"); hash_update($cc, "c"); echo hash_final($cc), " ", hash("crc32b", "abc"), "\n";
t('final', function() { $c = hash_init("md5"); hash_final($c); return hash_update($c, "x"); });
t('pbkdf2', fn() => [hash_pbkdf2("sha256", "password", "salt", 1000), hash_pbkdf2("sha256", "password", "salt", 1000, 20), bin2hex(hash_pbkdf2("sha1", "p", "s", 2, 10, true)), hash_pbkdf2("sha512", "p", "s", 1, 200)]);
t('hkdf', fn() => [bin2hex(hash_hkdf("sha256", "key")), bin2hex(hash_hkdf("sha256", "key", 50, "info", "salt"))]);
t('equals', fn() => [hash_equals("abc", "abc"), hash_equals("abc", "abd"), hash_equals("abc", "ab")]);
t('bad', fn() => hash("nope", "x"));
t('badhmac', fn() => hash_hmac("crc32", "x", "k"));
t('badinit', fn() => hash_init("crc32", HASH_HMAC, "k"));
t('badkey', fn() => hash_init("md5", HASH_HMAC));
t('binary', fn() => strlen(hash("sha256", "x", true)));
t('hmacalgos', fn() => count(hash_hmac_algos()) > 10);
