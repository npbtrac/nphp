<?php
// exif_read_data(), exif_thumbnail(), exif_imagetype() and exif_tagname()
// on php-src's exif test images: every section, both array shapes,
// thumbnails, files, streams and URLs, the encoding settings and the
// errors.
require __DIR__ . '/exif_images.inc';

// Long strings (thumbnails, maker notes) as their hash; floats as their
// bytes, so the dump doesn't depend on how floats are printed.
function show_exif_result($exif_result): void
{
    if (is_array($exif_result)) {
        unset($exif_result['FileDateTime'], $exif_result['FILE']['FileDateTime']);
        array_walk_recursive($exif_result, function (&$item_value) {
            if (is_string($item_value) && strlen($item_value) > 64) {
                $item_value = 'md5:' . md5($item_value) . ':' . strlen($item_value);
            } elseif (is_float($item_value)) {
                $item_value = 'float:' . bin2hex(pack('E', $item_value));
            }
        });
    }
    var_dump($exif_result);
}

function show_call(callable $call_target): void
{
    try {
        var_dump($call_target());
    } catch (Throwable $thrown_error) {
        echo get_class($thrown_error), ': ', $thrown_error->getMessage(), "\n";
    }
}

$image_dir = sys_get_temp_dir() . '/nphp_exif_read_' . getmypid();
mkdir($image_dir);
foreach ($exif_image_items as $image_name => $image_bytes) {
    $image_path = "$image_dir/$image_name";
    file_put_contents($image_path, $image_bytes);
    echo "== $image_name\n";
    show_exif_result(exif_read_data($image_path));
    show_exif_result(exif_read_data($image_path, null, true, true));
    $thumbnail_bytes = exif_thumbnail($image_path, $thumbnail_width, $thumbnail_height, $thumbnail_type);
    var_dump($thumbnail_bytes === false ? false : md5($thumbnail_bytes), $thumbnail_width, $thumbnail_height, $thumbnail_type);
    var_dump(exif_imagetype($image_path));
}

// The sections asked for.
$image_path = "$image_dir/test2.jpg";
foreach (['', 'FILE', 'ANY_TAG', 'IFD0,EXIF', 'COMMENT THUMBNAIL', 'GPS', 'gps', 'COMPUTED', "COMMENT\0GPS", ',,,', 'EXIF'] as $section_text) {
    $exif_result = exif_read_data($image_path, $section_text);
    echo json_encode($section_text), ': ', is_array($exif_result) ? count($exif_result) : var_export($exif_result, true), "\n";
}
var_dump(exif_read_data("$image_dir/redhat-bug1362571.jpg", 'MAKERNOTE') !== false);

// Streams: where they are left, and what a stream doesn't tell.
$memory_stream = fopen('php://memory', 'r+');
fwrite($memory_stream, $exif_image_items['test2.jpg']);
fseek($memory_stream, 17);
show_exif_result(exif_read_data($memory_stream, null, true, true));
var_dump(ftell($memory_stream));
rewind($memory_stream);
exif_read_data($memory_stream);
var_dump(ftell($memory_stream));
rewind($memory_stream);
var_dump(md5(exif_thumbnail($memory_stream, $thumbnail_width, $thumbnail_height, $thumbnail_type)), $thumbnail_width, $thumbnail_height, $thumbnail_type, ftell($memory_stream));
fclose($memory_stream);
$file_stream = fopen("$image_dir/image017.tiff", 'rb');
fseek($file_stream, 5);
show_exif_result(exif_read_data($file_stream));
var_dump(ftell($file_stream));
rewind($file_stream);
exif_read_data($file_stream);
var_dump(ftell($file_stream));
fclose($file_stream);
$data_url = 'data://image/jpeg;base64,' . base64_encode($exif_image_items['test2.jpg']);
show_exif_result(exif_read_data($data_url));
var_dump(exif_imagetype($data_url));
$empty_stream = fopen('php://memory', 'r+');
show_call(fn () => exif_read_data($empty_stream));
fclose($empty_stream);
show_call(fn () => exif_read_data($empty_stream));
show_call(fn () => exif_thumbnail($empty_stream));

// Errors.
show_call(fn () => exif_read_data("$image_dir/missing.jpg"));
show_call(fn () => exif_read_data($image_dir));
show_call(fn () => exif_read_data(''));
show_call(fn () => exif_read_data("a\0b"));
show_call(fn () => exif_read_data([]));
show_call(fn () => exif_read_data(new stdClass()));
show_call(fn () => exif_thumbnail(''));
show_call(fn () => exif_thumbnail("$image_dir/test1.jpg"));
show_call(fn () => exif_imagetype(''));
show_call(fn () => exif_imagetype("a\0b"));
show_call(fn () => exif_imagetype(sys_get_temp_dir() . '/nphp_exif_missing.jpg'));
show_call(fn () => exif_imagetype(__FILE__));
file_put_contents("$image_dir/short.jpg", "\xFF");
show_call(fn () => exif_read_data("$image_dir/short.jpg"));
file_put_contents("$image_dir/short.jpg", "\xFF\xD8\xFF");
show_call(fn () => exif_read_data("$image_dir/short.jpg"));
file_put_contents("$image_dir/short.jpg", 'GIF89a.....');
show_call(fn () => exif_read_data("$image_dir/short.jpg"));
show_call(fn () => exif_imagetype("$image_dir/short.jpg"));
foreach ([0, 0x10F, 0x8769, 0x9286, 0xA005, 0xFFFF, 0xFFFE, 0xFFFD, 0x1234, -1, 0x1000010F, 65536 + 0x10F, PHP_INT_MAX, PHP_INT_MIN] as $tag_number) {
    var_dump(exif_tagname($tag_number));
}

// The encoding settings.
show_call(fn () => ini_set('exif.encode_unicode', 'bogus'));
show_call(fn () => ini_set('exif.decode_unicode_motorola', 'UCS-2LE, bogus'));
show_call(fn () => ini_set('exif.decode_unicode_intel', ''));
show_call(fn () => ini_set('exif.encode_jis', ''));
show_call(fn () => ini_set('exif.encode_jis', '"UTF-8"'));
show_call(fn () => ini_set('exif.encode_jis', ' UTF-8 , auto'));
show_call(fn () => ini_set('exif.encode_jis', ','));
var_dump(ini_get('exif.encode_jis'), ini_get('exif.decode_unicode_intel'));
ini_restore('exif.decode_unicode_intel');
ini_restore('exif.encode_jis');
foreach (['ISO-8859-15', 'UTF-8', 'ASCII', 'UTF-16LE'] as $encoding_name) {
    ini_set('exif.encode_unicode', $encoding_name);
    foreach (['bug64739.jpg', 'test2.jpg', 'test4.jpg', 'exif_encoding_crash.jpg', 'bug72603.jpg'] as $image_name) {
        $exif_result = exif_read_data("$image_dir/$image_name", null, true);
        echo json_encode($encoding_name), " $image_name: ", json_encode([
            $exif_result['COMPUTED']['UserComment'] ?? null,
            $exif_result['COMPUTED']['UserCommentEncoding'] ?? null,
            $exif_result['WINXP'] ?? null,
        ], JSON_INVALID_UTF8_SUBSTITUTE), "\n";
    }
}
ini_set('exif.encode_unicode', 'UTF-8');
ini_set('exif.decode_unicode_intel', 'UTF-8');
mb_substitute_character('none');
echo json_encode(exif_read_data("$image_dir/bug64739.jpg", null, true)['WINXP'] ?? null), "\n";
mb_substitute_character(0x2A);
echo json_encode(exif_read_data("$image_dir/bug64739.jpg", null, true)['WINXP'] ?? null), "\n";
mb_convert_encoding("\xFF\xFE", 'UTF-16', 'UTF-8');
var_dump(mb_get_info('illegal_chars'));
exif_read_data("$image_dir/bug64739.jpg");
var_dump(mb_get_info('illegal_chars'));

foreach (scandir($image_dir) as $file_name) {
    if ($file_name !== '.' && $file_name !== '..') {
        unlink("$image_dir/$file_name");
    }
}
rmdir($image_dir);
