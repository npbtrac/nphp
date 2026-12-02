<?php
// SPL's file classes: SplFileInfo, DirectoryIterator, FilesystemIterator,
// RecursiveDirectoryIterator and GlobIterator, on a temporary tree.
// Directory order is the file system's, so listings are sorted, and
// paths are printed relative to the tree's root.

$root = sys_get_temp_dir() . '/nphp-spl-file-info-' . getmypid() . '-' . mt_rand();
mkdir("$root/sub/deeper", 0777, true);
mkdir("$root/empty");
file_put_contents("$root/alpha.txt", "alpha\n");
file_put_contents("$root/beta.tar.gz", str_repeat('b', 10));
file_put_contents("$root/.hidden", '');
file_put_contents("$root/sub/one.php", '<?php');
file_put_contents("$root/sub/deeper/two.txt", 'two');
symlink("$root/sub", "$root/link-to-sub");
symlink("$root/missing", "$root/dangling");

function relative_path($path) {
    global $root;
    return str_starts_with($path, $root) ? '<root>' . substr($path, strlen($root)) : $path;
}

function show_error(callable $action) {
    global $root;
    try {
        $result = $action();
        var_dump($result);
    } catch (Throwable $error) {
        echo get_class($error), ': ', str_replace($root, '<root>', $error->getMessage()), "\n";
    }
}

echo "== SplFileInfo\n";
$info = new SplFileInfo("$root/beta.tar.gz");
var_dump(
    relative_path($info->getPath()),
    $info->getFilename(),
    $info->getExtension(),
    $info->getBasename(),
    $info->getBasename('.gz'),
    relative_path($info->getPathname()),
    relative_path((string) $info),
    $info->getSize(),
    $info->getType(),
    $info->isFile(),
    $info->isDir(),
    $info->isLink(),
    $info->isReadable(),
    $info->isWritable(),
    $info->getPerms() & 0170000,
    $info->getMTime() === filemtime("$root/beta.tar.gz"),
    $info->getInode() === fileinode("$root/beta.tar.gz"),
    $info->getRealPath() === realpath("$root/beta.tar.gz"),
);
foreach (['x', '/', 'a/', 'a//b//', '/a', 'dir/file.', '.hidden', 'name.ext/'] as $path) {
    $info = new SplFileInfo($path);
    echo json_encode([$path, $info->getPath(), $info->getFilename(), $info->getExtension(), $info->getBasename(), $info->getPathname()]), "\n";
}
var_dump(new SplFileInfo('some/dir/file.txt'));
print_r(new SplFileInfo('file.txt'));
echo "\n";

echo "== stat errors\n";
$missing = new SplFileInfo("$root/nope");
show_error(fn() => $missing->getSize());
show_error(fn() => $missing->getType());
show_error(fn() => $missing->getMTime());
show_error(fn() => $missing->isFile());
show_error(fn() => $missing->isReadable());
show_error(fn() => $missing->getRealPath());
show_error(fn() => $missing->getLinkTarget());
show_error(fn() => (new SplFileInfo("$root/alpha.txt"))->getLinkTarget());
show_error(fn() => relative_path((new SplFileInfo("$root/link-to-sub"))->getLinkTarget()));
show_error(fn() => (new SplFileInfo("$root/dangling"))->isLink());
show_error(fn() => (new SplFileInfo(''))->getSize());
show_error(fn() => new SplFileInfo("a\0b"));

echo "== info classes\n";
class LoudInfo extends SplFileInfo {
    public function __construct($path) {
        echo 'LoudInfo(', relative_path($path), ")\n";
        parent::__construct($path);
    }
}
class QuietInfo extends SplFileInfo {}
$info = new SplFileInfo("$root/sub/one.php");
echo get_class($info->getFileInfo()), ' ', get_class($info->getPathInfo()), "\n";
$info->setInfoClass('LoudInfo');
echo relative_path($info->getPathInfo()->getPathname()), "\n";
echo relative_path($info->getFileInfo()->getPathname()), "\n";
$info->setInfoClass('QuietInfo');
echo get_class($info->getFileInfo()), ' ', get_class($info->getPathInfo('SplFileInfo')), "\n";
show_error(fn() => $info->getFileInfo('SplFileInfo'));
show_error(fn() => $info->getPathInfo('stdClass'));
show_error(fn() => $info->getPathInfo('NoSuchClass'));
show_error(fn() => $info->setInfoClass('stdClass'));
show_error(fn() => $info->setFileClass('stdClass'));
var_dump((new SplFileInfo('/'))->getPathInfo()->getPathname());
var_dump((new SplFileInfo('file'))->getPathInfo()->getPathname());
var_dump((new SplFileInfo(''))->getPathInfo());

class NoParentInfo extends SplFileInfo {
    public function __construct() {}
}
$bare = new NoParentInfo();
show_error(fn() => $bare->getFilename());
show_error(fn() => $bare->getPath());
show_error(fn() => $bare->getSize());
show_error(fn() => $bare->getPathInfo());
print_r($bare);
echo "\n";

echo "== DirectoryIterator\n";
$names = [];
foreach (new DirectoryIterator($root) as $key => $entry) {
    $names[] = [$entry->getFilename(), $entry->isDot(), $entry->isDir(), $entry->getExtension()];
    if (!is_int($key) || $entry !== $entry->current()) {
        echo "unexpected key or value\n";
    }
}
sort($names);
foreach ($names as $name) {
    echo json_encode($name), "\n";
}
$iterator = new DirectoryIterator("$root/sub/");
var_dump(relative_path($iterator->getPath()));
$count = 0;
while ($iterator->valid()) {
    $count++;
    $iterator->next();
}
var_dump($count, $iterator->valid(), $iterator->getFilename(), $iterator->getPathname());
$iterator->seek(1);
var_dump($iterator->key());
show_error(fn() => $iterator->seek(99));
$iterator->rewind();
var_dump($iterator->key(), $iterator->valid());
$clone = clone $iterator;
$clone->next();
var_dump($clone->key(), $iterator->key());
show_error(fn() => new DirectoryIterator("$root/nope"));
show_error(fn() => new DirectoryIterator("$root/alpha.txt"));
show_error(fn() => new DirectoryIterator(''));
show_error(fn() => $iterator->__construct($root));

class NoParentDirectory extends DirectoryIterator {
    public function __construct() {}
}
$bare = new NoParentDirectory();
show_error(fn() => $bare->valid());
show_error(fn() => $bare->getFilename());
show_error(fn() => $bare->getPath());
foreach ($bare as $entry) {
    echo "never\n";
}
echo "empty loop done\n";

echo "== FilesystemIterator\n";
$iterator = new FilesystemIterator($root);
var_dump($iterator->getFlags() === (FilesystemIterator::KEY_AS_PATHNAME | FilesystemIterator::CURRENT_AS_FILEINFO | FilesystemIterator::SKIP_DOTS));
$entries = [];
foreach ($iterator as $key => $value) {
    $entries[] = relative_path($key) . ' => ' . get_class($value) . ' ' . $value->getFilename();
}
sort($entries);
echo implode("\n", $entries), "\n";
$iterator->setFlags(FilesystemIterator::KEY_AS_FILENAME | FilesystemIterator::CURRENT_AS_PATHNAME);
$entries = [];
foreach ($iterator as $key => $value) {
    $entries[] = $key . ' => ' . relative_path($value);
}
sort($entries);
echo implode("\n", $entries), "\n";
var_dump($iterator->getFlags());
$iterator = new FilesystemIterator("$root/sub", FilesystemIterator::CURRENT_AS_SELF);
$entries = [];
foreach ($iterator as $key => $value) {
    $entries[] = relative_path($key) . ' ' . ($value === $iterator ? 'self' : 'other');
}
sort($entries);
echo implode("\n", $entries), "\n";
$iterator = new FilesystemIterator("$root/empty");
var_dump($iterator->valid(), iterator_count($iterator));

echo "== RecursiveDirectoryIterator\n";
$recursive = new RecursiveIteratorIterator(
    new RecursiveDirectoryIterator($root, FilesystemIterator::SKIP_DOTS),
    RecursiveIteratorIterator::SELF_FIRST
);
$entries = [];
foreach ($recursive as $path => $file) {
    $inner = $recursive->getInnerIterator();
    $entries[] = relative_path($path) . ' depth=' . $recursive->getDepth()
        . ' sub=' . $inner->getSubPath() . ' subname=' . $inner->getSubPathname();
}
sort($entries);
echo implode("\n", $entries), "\n";
$recursive = new RecursiveIteratorIterator(
    new RecursiveDirectoryIterator($root, FilesystemIterator::SKIP_DOTS | FilesystemIterator::FOLLOW_SYMLINKS | FilesystemIterator::KEY_AS_FILENAME | FilesystemIterator::CURRENT_AS_PATHNAME)
);
$entries = [];
foreach ($recursive as $name => $path) {
    $entries[] = $name . ' ' . relative_path($path);
}
sort($entries);
echo implode("\n", $entries), "\n";
$directory = new RecursiveDirectoryIterator($root);
$children = [];
foreach ($directory as $path => $file) {
    $children[] = $directory->getFilename() . ':' . json_encode([$directory->hasChildren(), $directory->hasChildren(true)]);
}
sort($children);
echo implode("\n", $children), "\n";
$directory = new RecursiveDirectoryIterator("$root/sub", FilesystemIterator::SKIP_DOTS);
while ($directory->valid() && $directory->getFilename() !== 'deeper') {
    $directory->next();
}
$child = $directory->getChildren();
var_dump(get_class($child), $child->getSubPath(), $child->getSubPathname());
var_dump(relative_path($child->getPath()), $child->getFlags());

echo "== GlobIterator\n";
$glob = new GlobIterator("$root/*.txt");
var_dump(count($glob));
foreach ($glob as $key => $value) {
    var_dump(relative_path($key), $value->getFilename(), relative_path($glob->getPath()));
}
$glob = new GlobIterator("$root/*/*", FilesystemIterator::KEY_AS_FILENAME | FilesystemIterator::CURRENT_AS_PATHNAME);
foreach ($glob as $key => $value) {
    echo $key, ' ', relative_path($value), "\n";
}
$glob = new GlobIterator("$root/*.nothing");
var_dump(count($glob), $glob->valid(), iterator_to_array($glob));
show_error(fn() => clone $glob);
class NoParentGlob extends GlobIterator {
    public function __construct() {}
}
show_error(fn() => (new NoParentGlob())->count());
$dir = new DirectoryIterator("glob://$root/sub/*");
foreach ($dir as $key => $entry) {
    echo $key, ' ', $entry->getFilename(), ' ', relative_path($entry->getPath()), "\n";
}

// Clean up the tree.
$cleanup = new RecursiveIteratorIterator(
    new RecursiveDirectoryIterator($root, FilesystemIterator::SKIP_DOTS),
    RecursiveIteratorIterator::CHILD_FIRST
);
foreach ($cleanup as $path => $file) {
    if ($file->isDir() && !$file->isLink()) {
        rmdir($path);
    } else {
        unlink($path);
    }
}
rmdir($root);
var_dump(file_exists($root));
