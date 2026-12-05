<?php
function t($label, $callback) { try { $result = $callback(); echo $label, ': ', var_export($result, true), "\n"; } catch (Throwable $e) { echo $label, ': ', get_class($e), ': ', $e->getMessage(), "\n"; } }
$gif = base64_decode("R0lGODlhAQABAIAAAP///wAAACH5BAEAAAAALAAAAAABAAEAAAICRAEAOw==");
$png = "\x89PNG\r\n\x1a\n" . pack("N", 13) . "IHDR" . pack("NNCCCCC", 48, 32, 8, 6, 0, 0, 0) . "\0\0\0\0";
$bmp = "BM" . str_repeat("\0", 12) . pack("VVVvv", 40, 3, -2, 1, 24) . str_repeat("\0", 40);
$jpg = "\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00\xff\xc0\x00\x11\x08\x00\x20\x00\x30\x03\x01\x22\x00\x02\x11\x01\x03\x11\x01\xff\xd9";
t('img', fn() => [getimagesizefromstring($gif), getimagesizefromstring($png), getimagesizefromstring($bmp), getimagesizefromstring($jpg, $info), $info, getimagesizefromstring("nope"), image_type_to_mime_type(IMAGETYPE_WEBP), image_type_to_extension(IMAGETYPE_JPEG), image_type_to_extension(IMAGETYPE_PNG, false), image_type_to_extension(99)]);
t('imgfile', fn() => getimagesize("/nope.png"));
t('ip', fn() => [ip2long("192.168.1.1"), ip2long("256.1.1.1"), ip2long("1.2.3"), long2ip(3232235777), long2ip(-1), bin2hex(inet_pton("127.0.0.1")), bin2hex(inet_pton("::1")), inet_pton("x"), inet_ntop(inet_pton("fe80::1")), inet_ntop("abc")]);

// getimagesize() reads a wrapper's path through a stream.
var_dump(getimagesize('data://image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=='));
