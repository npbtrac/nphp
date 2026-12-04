<?php
function t($label, $callback) { try { $result = $callback(); echo $label, ': ', var_export($result, true), "\n"; } catch (Throwable $e) { echo $label, ': ', get_class($e), ': ', $e->getMessage(), "\n"; } }
t('resp', fn() => [http_response_code(), http_response_code(404), http_response_code(), headers_sent(), setcookie("a","b"), headers_list(), header("X: y"), ignore_user_abort(), set_time_limit(5), connection_status(), memory_get_usage() > 0, php_sapi_name(), get_cfg_var("x"), php_ini_loaded_file(), getenv("NOPE"), putenv("NPHPX=1"), getenv("NPHPX"), putenv("NPHPX"), getenv("NPHPX")]);
t('putbad', fn() => putenv("=x"));
foreach ([["5.2", "5.10"], ["1.0rc1", "1.0"], ["1.0.0-dev", "1.0.0-alpha"], ["1.0pl1", "1.0"], ["1.#", "1.0"], ["", "1"], ["1.0", "1.0.0"], ["1.0.0", "1.0"], ["1.0a", "1.0"], ["8.5.0", "8.5.0-dev"], ["1-beta", "1.0-RC1"], ["1..2", "1.2"], ["v1.2", "1.2"], ["7.4.33", "8.0.0"], ["1.0", "1.0.0.0"]] as [$a, $b]) echo "$a vs $b: ", version_compare($a, $b), " ", var_export(version_compare($a, $b, ">="), true), "\n";
t('vcbad', fn() => version_compare("1", "2", "~"));
t('misc', fn() => [is_string(microtime()), 1, is_float(microtime(true)), count(gettimeofday()), count(hrtime()), is_int(hrtime(true)), strlen(uniqid()), strlen(uniqid("p_")), strlen(uniqid("", true)), uniqid() !== uniqid(), php_uname("s"), getmypid() > 0, is_array(sys_getloadavg()), get_include_path(), set_include_path("/x"), get_include_path(), setlocale(LC_ALL, 0), setlocale(LC_ALL, "C"), localeconv()["decimal_point"], usleep(1), sleep(0)]);
t('uname', fn() => php_uname("zz"));
ob_start(); echo "x"; $hs = headers_sent(); ob_end_clean(); var_dump($hs);
echo "out\n"; var_dump(headers_sent($f, $l), basename($f), $l);
t("uname2", fn() => php_uname("q"));
// '=' is an operator too (Composer's semver uses it).
var_dump(version_compare('1.0.0', '1.0', '='), version_compare('1.0', '1.1', '='));
