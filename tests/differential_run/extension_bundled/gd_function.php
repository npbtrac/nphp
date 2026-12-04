<?php
// The gd extension: drawing into small true colour and palette images
// and reading the pixels back with imagecolorat(), colours and palettes,
// sizes, copies, filters, and images written and read back again. Only
// what PHP's bundled libgd and a system libgd 2.3 agree on is compared
// here (the encoded bytes of most formats and the resampling filters
// differ between them; php-src's own ext/gd tests cover the bundled
// copy's results).

function dump_pixels(GdImage $image): string
{
    $pixel_text = '';
    for ($y = 0; $y < imagesy($image); $y++) {
        for ($x = 0; $x < imagesx($image); $x++) {
            $pixel_text .= dechex(imagecolorat($image, $x, $y)) . ' ';
        }
        $pixel_text .= "\n";
    }
    return $pixel_text;
}

echo "--- true colour drawing\n";
$image = imagecreatetruecolor(12, 8);
var_dump($image instanceof GdImage, imageistruecolor($image), imagesx($image), imagesy($image));
$red = imagecolorallocate($image, 255, 0, 0);
$green = imagecolorallocatealpha($image, 0, 255, 0, 64);
var_dump($red, $green, imagecolorstotal($image));
imagefilledrectangle($image, 1, 1, 5, 4, $red);
imagerectangle($image, 0, 0, 11, 7, 0x0000ff);
imageline($image, 0, 7, 11, 0, 0xffff00);
imagesetpixel($image, 10, 6, $green);
imagedashedline($image, 2, 6, 9, 6, 0x00ffff);
echo dump_pixels($image);
var_dump(imagecolorsforindex($image, $red), imagecolorsforindex($image, imagecolorat($image, 10, 6)));
var_dump(imagecolorat($image, 12, 0));

echo "--- palette drawing\n";
$palette = imagecreate(10, 6);
$white = imagecolorallocate($palette, 255, 255, 255);
$black = imagecolorallocate($palette, 0, 0, 0);
$blue = imagecolorallocate($palette, 0, 0, 255);
var_dump(imageistruecolor($palette), imagecolorstotal($palette), $white, $black, $blue);
imagefilledellipse($palette, 4, 3, 7, 5, $blue);
imageellipse($palette, 4, 3, 9, 5, $black);
imagearc($palette, 4, 3, 6, 4, 0, 180, $black);
echo dump_pixels($palette);
var_dump(imagecolorexact($palette, 0, 0, 255), imagecolorexact($palette, 1, 2, 3));
var_dump(imagecolorclosest($palette, 10, 10, 250), imagecolorresolve($palette, 10, 20, 30));
var_dump(imagecolortransparent($palette), imagecolortransparent($palette, $white), imagecolortransparent($palette));
imagecolorset($palette, $blue, 1, 2, 3);
var_dump(imagecolorsforindex($palette, $blue));
var_dump(imagecolordeallocate($palette, $black), imageinterlace($palette), imageinterlace($palette, true));
imagepalettetotruecolor($palette);
var_dump(imageistruecolor($palette), dechex(imagecolorat($palette, 4, 3)));

echo "--- polygons, fill and text\n";
$canvas = imagecreatetruecolor(16, 12);
imagefilledpolygon($canvas, [1, 1, 14, 2, 8, 10], 0x808080);
imagepolygon($canvas, [0, 0, 15, 0, 15, 11, 0, 11], 0xffffff);
imageopenpolygon($canvas, [2, 9, 6, 5, 10, 9], 0xff00ff);
imagefill($canvas, 13, 10, 0x003300);
echo dump_pixels($canvas);
$text = imagecreatetruecolor(30, 16);
imagestring($text, 1, 1, 1, 'Ab', 0xffffff);
imagechar($text, 2, 14, 2, 'x', 0xff0000);
imagestringup($text, 1, 20, 14, 'g', 0x00ff00);
imagecharup($text, 1, 25, 14, 'h', 0x0000ff);
echo md5(dump_pixels($text)), "\n";
var_dump(imagefontwidth(1), imagefontheight(1), imagefontwidth(5), imagefontheight(9), imagefontwidth(-1));

echo "--- styles, thickness, clipping, settings\n";
$styled = imagecreatetruecolor(10, 4);
imagesetstyle($styled, [0xff0000, 0xff0000, 0x00ff00, IMG_COLOR_TRANSPARENT]);
imageline($styled, 0, 1, 9, 1, IMG_COLOR_STYLED);
imagesetthickness($styled, 2);
imageline($styled, 0, 3, 9, 3, 0x0000ff);
echo dump_pixels($styled);
imagesetclip($styled, 2, 1, 7, 2);
var_dump(imagegetclip($styled));
imagefilledrectangle($styled, 0, 0, 9, 3, 0xffffff);
echo dump_pixels($styled);
var_dump(imageresolution($styled), imageresolution($styled, 300), imageresolution($styled), imageresolution($styled, 72, 144), imageresolution($styled));
var_dump(imagealphablending($styled, false), imagesavealpha($styled, true), imageantialias($styled, true));

echo "--- copies and transforms\n";
$source = imagecreatetruecolor(6, 4);
for ($y = 0; $y < 4; $y++) {
    for ($x = 0; $x < 6; $x++) {
        imagesetpixel($source, $x, $y, ($x * 40) << 16 | ($y * 60) << 8 | 0x10);
    }
}
$target = imagecreatetruecolor(8, 6);
imagecopy($target, $source, 1, 1, 0, 0, 6, 4);
echo dump_pixels($target);
$resized = imagecreatetruecolor(3, 2);
imagecopyresized($resized, $source, 0, 0, 0, 0, 3, 2, 6, 4);
echo dump_pixels($resized);
$merged = imagecreatetruecolor(6, 4);
imagefill($merged, 0, 0, 0xffffff);
imagecopymerge($merged, $source, 0, 0, 0, 0, 6, 4, 50);
echo dump_pixels($merged);
$cropped = imagecrop($source, ['x' => 1, 'y' => 1, 'width' => 3, 'height' => 2]);
echo dump_pixels($cropped);
$flipped = imagecrop($source, ['x' => 0, 'y' => 0, 'width' => 6, 'height' => 4]);
imageflip($flipped, IMG_FLIP_BOTH);
echo dump_pixels($flipped);
$rotated = imagerotate($source, 90, 0);
var_dump(imagesx($rotated), imagesy($rotated));
var_dump(imageaffinematrixget(IMG_AFFINE_TRANSLATE, ['x' => 2, 'y' => 3]));
var_dump(imageaffinematrixconcat([1, 0, 0, 1, 2, 3], [2, 0, 0, 2, 0, 0]));
var_dump(imagegetinterpolation($source), imagesetinterpolation($source, IMG_NEAREST_NEIGHBOUR), imagegetinterpolation($source));

echo "--- filters\n";
foreach ([
    [IMG_FILTER_NEGATE],
    [IMG_FILTER_GRAYSCALE],
    [IMG_FILTER_BRIGHTNESS, 40],
    [IMG_FILTER_COLORIZE, 10, -20, 30, 0],
] as $filter) {
    $filtered = imagecrop($source, ['x' => 0, 'y' => 0, 'width' => 6, 'height' => 4]);
    var_dump(imagefilter($filtered, ...$filter));
    echo dump_pixels($filtered);
}

echo "--- written and read back\n";
$photo = imagecreatetruecolor(24, 16);
for ($y = 0; $y < 16; $y++) {
    for ($x = 0; $x < 24; $x++) {
        imagesetpixel($photo, $x, $y, ($x * 10) << 16 | ($y * 15) << 8 | (($x + $y) * 5));
    }
}
$path = __DIR__ . '/gd_function.tmp';
foreach (['png', 'jpeg', 'webp', 'bmp', 'gif', 'wbmp'] as $format) {
    ob_start();
    var_dump(('image' . $format)($photo));
    $data = ob_get_clean();
    $data = substr($data, 0, -strlen("bool(true)\n"));
    file_put_contents($path, $data);
    $read = ('imagecreatefrom' . $format)($path);
    echo $format, ': ', imagesx($read), 'x', imagesy($read), ' ', imageistruecolor($read) ? 'true colour' : 'palette', "\n";
    if (in_array($format, ['png', 'bmp'], true)) {
        var_dump(dump_pixels($read) === dump_pixels($photo));
    }
}
var_dump(imagepng($photo, $path, 9), imagesx(imagecreatefrompng($path)));
var_dump(imagejpeg($photo, $path, 90));
var_dump(getimagesize($path)[0], getimagesize($path)['mime']);
$from_string = imagecreatefromstring(file_get_contents($path));
var_dump(imagesx($from_string), imagesy($from_string));
unlink($path);

echo "--- errors\n";
var_dump(@imagecreatefromstring('not an image at all'));
var_dump(imagecreatefromstring('short'));
var_dump(imagecreatefrompng(__DIR__ . '/gd_function.missing'));
file_put_contents($path, 'not a png file');
var_dump(imagecreatefrompng($path));
unlink($path);
foreach ([
    fn () => imagecreatetruecolor(0, 10),
    fn () => imagecreate(10, -1),
    fn () => imagecolorallocate($image, 256, 0, 0),
    fn () => imagecolorallocatealpha($image, 0, 0, 0, 128),
    fn () => imagecolorsforindex($palette, 999),
    fn () => imagepng($image, null, 10),
    fn () => imagejpeg($image, null, 101),
    fn () => imagesetstyle($image, []),
    fn () => imagescale($image, -1, -1),
    fn () => imagefilter($image, 99),
    fn () => imageflip($image, 9),
    fn () => imagecrop($image, ['x' => 0, 'y' => 0, 'width' => 1]),
    fn () => imagepolygon($image, [1, 2, 3], 0),
    fn () => imagegif($image, []),
    fn () => new GdImage(),
    fn () => clone $image,
    fn () => serialize($image),
] as $call) {
    try {
        var_dump($call());
    } catch (Throwable $error) {
        echo get_class($error), ': ', $error->getMessage(), "\n";
    }
}
var_dump(imagetypes() & (IMG_GIF | IMG_JPG | IMG_PNG | IMG_WBMP | IMG_WEBP | IMG_BMP));
$info = gd_info();
var_dump($info['PNG Support'], $info['JPEG Support'], $info['WebP Support'], $info['GIF Create Support']);
