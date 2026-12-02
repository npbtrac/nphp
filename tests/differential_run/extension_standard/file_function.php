<?php
function t($label, $callback) { try { $result = $callback(); echo $label, ': ', var_export($result, true), "\n"; } catch (Throwable $e) { echo $label, ': ', get_class($e), ': ', $e->getMessage(), "\n"; } }
$d = sys_get_temp_dir() . '/nphp-file-test-' . getmypid();
@mkdir($d);
@array_map('unlink', glob("$d/*/*")); @array_map('rmdir', glob("$d/*", GLOB_ONLYDIR)); @array_map('unlink', glob("$d/*"));
chdir($d);
t('put', fn() => [file_put_contents("a.txt", "line1\nline2\r\n\nline4"), file_put_contents("a.txt", ["x", "y"], FILE_APPEND), file_get_contents("a.txt"), file_get_contents("a.txt", false, null, 2, 3), file_get_contents("a.txt", false, null, -3)]);
t('missing', fn() => file_get_contents("nope.txt"));
t('file', fn() => [file("a.txt"), file("a.txt", FILE_IGNORE_NEW_LINES | FILE_SKIP_EMPTY_LINES)]);
t('tests', fn() => [file_exists("a.txt"), is_file("a.txt"), is_dir("a.txt"), is_dir("."), is_readable("a.txt"), is_writable("a.txt"), is_writeable("nope"), is_executable("a.txt"), file_exists(""), file_exists("a\0b"), filesize("a.txt"), filetype("a.txt"), filetype("."), is_link("a.txt")]);
t('stat', fn() => [filesize("nope"), count(stat("a.txt")), array_keys(stat("a.txt"))]);
t('dirs', fn() => [mkdir("sub"), mkdir("sub"), mkdir("x/y/z", 0777, true), is_dir("x/y/z"), rmdir("x"), touch("sub/f"), scandir("sub"), scandir(".", SCANDIR_SORT_DESCENDING), scandir("nope")]);
t('glob', fn() => [glob("*.txt"), glob("*"), glob("s*/*"), glob("{a,sub}*", GLOB_BRACE), glob("*", GLOB_MARK), glob("*", GLOB_ONLYDIR), glob("zz*"), glob("zz*", GLOB_NOCHECK)]);
t('ops', fn() => [copy("a.txt", "b.txt"), rename("b.txt", "c.txt"), file_exists("b.txt"), unlink("c.txt"), unlink("c.txt"), copy("nope", "z"), rename("nope", "z"), rmdir("sub")]);
t('paths', fn() => [basename("/a/b/c.txt"), basename("/a/b/c.txt", ".txt"), basename("/a/b/"), basename("c.txt", "c.txt"), basename(""), dirname("/a/b/c"), dirname("/a/b/c", 2), dirname("a"), dirname("/a"), dirname("/"), dirname(""), dirname("a/b/"), dirname("//a//b//"), pathinfo("/www/htdocs/inc/lib.inc.php"), pathinfo("lib"), pathinfo(".htaccess"), pathinfo("/a/b.c", PATHINFO_EXTENSION), pathinfo("a/", PATHINFO_FILENAME)]);
t('dirbad', fn() => dirname("a", 0));
t('fnmatch', fn() => [fnmatch("*.txt", "a.txt"), fnmatch("*gr[ae]y", "dark grey"), fnmatch("a?c", "abc"), fnmatch("*.TXT", "a.txt", FNM_CASEFOLD), fnmatch("*", ".hidden", FNM_PERIOD), fnmatch("a/*", "a/b/c", FNM_PATHNAME), fnmatch("[!a]x", "bx"), fnmatch("\\*", "*")]);
t('misc', fn() => [realpath(".") === getcwd(), realpath("nope"), sys_get_temp_dir(), is_string($t = tempnam($d, "pre")) && str_starts_with(basename($t), "pre") && unlink($t), umask() >= 0]);
array_map('unlink', glob("$d/sub/*")); @rmdir("$d/sub"); @rmdir("$d/x/y/z"); @rmdir("$d/x/y"); @rmdir("$d/x"); @unlink("$d/a.txt");
@rmdir($d);
