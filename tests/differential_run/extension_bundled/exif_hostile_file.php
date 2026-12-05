<?php
// exif_read_data() and exif_thumbnail() of truncated and corrupted copies
// of php-src's exif test images (JPEG, TIFF of both byte orders, HEIF,
// maker notes): nphp must give PHP's results and messages, and never
// crash. Messages are counted and hashed, not shown (they quote the data).
require __DIR__ . '/exif_images.inc';

$message_items = [];
set_error_handler(function ($error_level, $error_text) use (&$message_items) {
    $message_items[] = $error_level . ':' . $error_text;
    return true;
});

// A result of a copy read from a stream: the array (floats as their
// bytes), the thumbnail, its size and type, and where the stream is left.
function read_exif_copy(string $image_bytes, bool $as_arrays, bool $read_thumbnail): array
{
    $memory_stream = fopen('php://memory', 'r+');
    fwrite($memory_stream, $image_bytes);
    rewind($memory_stream);
    $exif_result = exif_read_data($memory_stream, null, $as_arrays, $read_thumbnail);
    if (is_array($exif_result)) {
        array_walk_recursive($exif_result, function (&$item_value) {
            if (is_float($item_value)) {
                $item_value = bin2hex(pack('E', $item_value));
            }
        });
    }
    $thumbnail_bytes = exif_thumbnail($memory_stream, $thumbnail_width, $thumbnail_height, $thumbnail_type);
    $stream_position = ftell($memory_stream);
    fclose($memory_stream);
    return [
        $exif_result,
        $thumbnail_bytes === false ? false : md5($thumbnail_bytes),
        $thumbnail_width,
        $thumbnail_height,
        $thumbnail_type,
        $stream_position,
    ];
}

mt_srand(11);
$hostile_names = [
    'test2.jpg',
    'image016.tiff',
    'image017.tiff',
    'image014.jpg',
    'image027.tiff',
    'bug64739.jpg',
    'bug77950.tiff',
    'bug73115.jpg',
    'redhat-bug1362571.jpg',
    'sony.jpg',
    'image029.heic',
];
$total_count = 0;
foreach ($hostile_names as $image_name) {
    $image_bytes = $exif_image_items[$image_name];
    $image_length = strlen($image_bytes);
    // Every length up to 2 KB (the headers), then steps.
    $cut_hashes = [];
    $message_items = [];
    for ($cut_length = 0; $cut_length <= $image_length; $cut_length += $cut_length < 2048 ? 1 : 97) {
        $cut_hashes[] = md5(serialize(read_exif_copy(substr($image_bytes, 0, $cut_length), $cut_length % 2 == 0, true)));
    }
    echo "$image_name cut: ", md5(implode(',', $cut_hashes)), ' ', count($message_items), ' ', md5(implode("\n", $message_items)), "\n";
    $total_count += count($message_items);
    // Random bytes changed in the first 3 KB, where the IFDs are.
    $round_hashes = [];
    $message_items = [];
    for ($round_number = 0; $round_number < 400; $round_number++) {
        $broken_bytes = $image_bytes;
        $change_count = mt_rand(1, 8);
        for ($change_number = 0; $change_number < $change_count; $change_number++) {
            $broken_bytes[mt_rand(0, min($image_length, 3072) - 1)] = chr(mt_rand(0, 255));
        }
        $round_hashes[] = md5(serialize(read_exif_copy($broken_bytes, $round_number % 2 == 0, $round_number % 3 != 0)));
    }
    echo "$image_name broken: ", md5(implode(',', $round_hashes)), ' ', count($message_items), ' ', md5(implode("\n", $message_items)), "\n";
    $total_count += count($message_items);
}
echo "messages: $total_count\n";
restore_error_handler();

// Hand-made hostile files: deep and looping IFDs, huge counts and
// offsets, and a maker note pointing out of its tag.
function make_tiff_entry(int $tag_number, int $format_code, int $component_count, int $value_offset): string
{
    return pack('vvVV', $tag_number, $format_code, $component_count, $value_offset);
}
$crafted_items = [
    'ifd loop' => "II*\x00" . pack('V', 8) . pack('v', 1) . make_tiff_entry(0x8769, 4, 1, 8) . pack('V', 8),
    'next loop' => "II*\x00" . pack('V', 8) . pack('v', 1) . make_tiff_entry(0x010F, 2, 4, 0x41424344) . pack('V', 8),
    'huge count' => "MM\x00*" . pack('N', 8) . pack('n', 1) . pack('nnNN', 0x010F, 2, 0x7FFFFFFF, 26) . pack('N', 0),
    'huge offset' => "II*\x00" . pack('V', 8) . pack('v', 2) . make_tiff_entry(0x010F, 2, 64, 0xFFFFFFF0) . make_tiff_entry(0x9286, 7, 16, 0x7FFFFFFF) . pack('V', 0),
    'sub ifd' => "II*\x00" . pack('V', 8) . pack('v', 1) . make_tiff_entry(0x014A, 13, 1, 8) . pack('V', 0),
    'zero format' => "II*\x00" . pack('V', 8) . pack('v', 2) . make_tiff_entry(0x0100, 0, 1, 1) . make_tiff_entry(0x0101, 99, 1, 1) . pack('V', 0),
    'maker note' => "II*\x00" . pack('V', 8) . pack('v', 2) . make_tiff_entry(0x010F, 2, 6, 38) . make_tiff_entry(0x927C, 7, 38, 44) . pack('V', 0) . "Canon\x00" . pack('v', 3) . make_tiff_entry(1, 3, 1, 2) . make_tiff_entry(2, 4, 9, 0xFFFFFF) . make_tiff_entry(3, 2, 300, 0),
    'jpeg app1' => "\xFF\xD8\xFF\xE1" . pack('n', 30) . "Exif\x00\x00II*\x00" . pack('V', 8) . pack('v', 1) . make_tiff_entry(0x8825, 4, 1, 0x7FFFFFFF) . "\xFF\xD9",
    'jpeg comment' => "\xFF\xD8\xFF\xFE\x00\x05ab\x00\x01\xFF\xDA\x00\x02",
    'heif' => pack('N', 16) . "ftypheic" . pack('N', 0) . pack('N', 60) . 'meta' . str_repeat("\x00", 52),
];
foreach ($crafted_items as $crafted_name => $crafted_bytes) {
    echo "== $crafted_name\n";
    var_dump(read_exif_copy($crafted_bytes, true, true));
}
