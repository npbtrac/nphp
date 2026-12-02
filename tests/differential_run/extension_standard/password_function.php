<?php
function t($label, $callback) { try { $result = $callback(); echo $label, ': ', var_export($result, true), "\n"; } catch (Throwable $e) { echo $label, ': ', get_class($e), ': ', $e->getMessage(), "\n"; } }
t('crypt', fn() => [crypt("pw", "ab"), crypt("pw", "\$1\$salt\$"), crypt("pw", "\$5\$rounds=5000\$salt\$"), crypt("pw", "\$6\$salt\$"), crypt("pw", "\$2y\$04\$abcdefghijklmnopqrstuu"), crypt("pw", "\$2a\$04\$abcdefghijklmnopqrstuu"), crypt("pw", "_J9..abcd"), crypt("pw", "!!"), crypt("pw", "*0")]);
$h = password_hash("secret", PASSWORD_DEFAULT);
$h4 = password_hash("secret", PASSWORD_BCRYPT, ["cost" => 4]);
$a = password_hash("secret", PASSWORD_ARGON2ID, ["memory_cost" => 1024, "time_cost" => 1]);
t('verify', fn() => [strlen($h), substr($h, 0, 7), password_verify("secret", $h), password_verify("wrong", $h), password_verify("secret", $h4), password_verify("secret", $a), password_verify("wrong", $a), password_verify("pw", crypt("pw", "\$6\$salt\$")), password_verify("x", "")]);
t('info', fn() => [password_get_info($h), password_get_info($a), password_get_info("nope"), password_needs_rehash($h4, PASSWORD_DEFAULT), password_needs_rehash($h, PASSWORD_DEFAULT), password_needs_rehash($a, PASSWORD_ARGON2ID, ["memory_cost" => 1024, "time_cost" => 1]), password_needs_rehash($h, PASSWORD_ARGON2I), password_algos(), substr($a, 0, 30)]);
t('bad', fn() => password_hash("x", "nope"));
t('badcost', fn() => password_hash("x", PASSWORD_BCRYPT, ["cost" => 3]));
t('salt', fn() => strlen(password_hash("x", PASSWORD_BCRYPT, ["salt" => "abc", "cost" => 4])));
t('nul', fn() => password_hash("a\0b", PASSWORD_BCRYPT));
