<?php
// SplFileObject and SplTempFileObject: reading lines and CSV records as
// an iterator, the flags, seek(), the stream methods and the errors.
function t($label, $callback) { try { $result = $callback(); echo $label, ': ', json_encode($result), "\n"; } catch (Throwable $e) { echo $label, ': ', get_class($e), ': ', $e->getMessage(), "\n"; } }

$directory = sys_get_temp_dir() . '/nphp-spl-file-' . getmypid();
@mkdir($directory);
chdir($directory);
file_put_contents('lines.txt', "first\nsecond\r\n\nfourth\nlast");
file_put_contents('data.csv', "name,age\n\"Smith, J\",42\n\n\"multi\nline\",7\n");

$file = new SplFileObject('lines.txt');
t('class', fn () => [get_class($file), $file instanceof SeekableIterator, $file instanceof RecursiveIterator, $file->getFilename(), $file->getPath() === $directory || $file->getPath() === '', $file->getFlags(), $file->getMaxLineLen(), $file->getCsvControl()]);
$lines = [];
foreach ($file as $key => $line) { $lines[] = [$key, $line]; }
t('foreach', fn () => $lines);
t('after', fn () => [$file->valid(), $file->eof(), $file->key(), $file->current()]);
$file->setFlags(SplFileObject::DROP_NEW_LINE | SplFileObject::SKIP_EMPTY | SplFileObject::READ_AHEAD);
$lines = [];
foreach ($file as $key => $line) { $lines[] = [$key, $line]; }
t('flags', fn () => [$file->getFlags(), $lines]);
$file->setFlags(0);
t('seek', function () use ($file) { $file->seek(3); $a = [$file->key(), $file->current()]; $file->seek(100); return [$a, $file->key(), $file->current(), $file->valid()]; });
t('rewind', function () use ($file) { $file->rewind(); return [$file->key(), $file->fgets(), $file->key(), $file->fgets(), $file->key(), $file->current(), $file->ftell()]; });
t('fgetc', function () use ($file) { $file->rewind(); $chars = ''; while (($char = $file->fgetc()) !== false) { $chars .= $char; } return [strlen($chars), $file->key(), $file->eof()]; });
t('read past end', fn () => $file->fgets());
t('stream', function () use ($file) { $file->rewind(); return [$file->fread(3), $file->ftell(), $file->fseek(-4, SEEK_END), $file->fread(10), $file->fstat()['size'], $file->fflush(), $file->flock(LOCK_SH), $file->flock(LOCK_UN)]; });
t('to string', function () use ($file) { $file->rewind(); return [(string) $file, (string) $file, $file->getCurrentLine()]; });
t('max line', function () use ($file) { $file->rewind(); $file->setMaxLineLen(3); $result = [$file->fgets(), $file->fgets(), $file->getMaxLineLen()]; $file->setMaxLineLen(0); return $result; });
t('children', fn () => [$file->hasChildren(), $file->getChildren()]);
t('fscanf', function () { $scan = new SplFileObject('lines.txt'); return [$scan->fscanf('%s'), $scan->key(), $scan->fscanf('%s', $word), $word]; });

$csv = new SplFileObject('data.csv');
$csv->setFlags(SplFileObject::READ_CSV);
$csv->setCsvControl(',', '"', '\\');
$rows = [];
foreach ($csv as $key => $row) { $rows[] = [$key, $row]; }
t('csv', fn () => $rows);
$csv->setFlags(SplFileObject::READ_CSV | SplFileObject::SKIP_EMPTY | SplFileObject::READ_AHEAD | SplFileObject::DROP_NEW_LINE);
$rows = [];
foreach ($csv as $key => $row) { $rows[] = [$key, $row]; }
t('csv skip', fn () => $rows);
t('fgetcsv', function () { $csv = new SplFileObject('data.csv'); return [$csv->fgetcsv(',', '"', '\\'), $csv->fgetcsv(',', '"', '\\'), $csv->key()]; });
t('fgetcsv default', function () { $csv = new SplFileObject('data.csv'); return $csv->fgetcsv(); });
t('csv control', function () { $csv = new SplFileObject('data.csv'); $csv->setCsvControl(';', "'", ''); return $csv->getCsvControl(); });
t('csv control bad', function () { $csv = new SplFileObject('data.csv'); $csv->setCsvControl(';;'); });

$out = new SplFileObject('out.csv', 'w+');
t('write', fn () => [$out->fputcsv(['a b', 'c"d', 3], ',', '"', '\\'), $out->fwrite("tail\n"), $out->fwrite('xyz', 2), $out->fwrite('none', -1), $out->ftruncate(30), $out->ftell()]);
t('written', fn () => file_get_contents('out.csv'));
t('truncate bad', fn () => $out->ftruncate(-1));

$temp = new SplTempFileObject();
t('temp', function () use ($temp) { $temp->fwrite("one\ntwo\n"); $temp->rewind(); $lines = []; foreach ($temp as $line) { $lines[] = $line; } return [$lines, $temp->getFilename(), $temp->getPathname(), $temp->getPath()]; });
t('temp memory', fn () => (new SplTempFileObject(-1))->getPathname());
t('temp limit', fn () => (new SplTempFileObject(1024))->getPathname());

t('open file', function () { $info = new SplFileInfo('lines.txt'); $opened = $info->openFile(); return [get_class($opened), $opened->fgets()]; });
class MyFile extends SplFileObject {}
t('file class', function () { $info = new SplFileInfo('lines.txt'); $info->setFileClass('MyFile'); return get_class($info->openFile('r')); });
t('file class bad', function () { (new SplFileInfo('lines.txt'))->setFileClass('SplFileInfo'); });
class LineFile extends SplFileObject { public function getCurrentLine(): string { return strtoupper(parent::fgets()); } }
t('overridden line', function () { $lines = []; foreach (new LineFile('lines.txt') as $key => $line) { $lines[] = [$key, $line]; } return $lines; });

t('missing', fn () => new SplFileObject('missing.txt'));
t('directory', fn () => new SplFileObject($directory));
t('bad mode', fn () => new SplFileObject('lines.txt', 'z'));
t('nul', fn () => new SplFileObject("a\0b"));
t('twice', function () { $file = new SplFileObject('lines.txt'); $file->__construct('lines.txt'); });
t('clone', fn () => clone new SplFileObject('lines.txt'));
t('uninitialized', function () { $file = (new ReflectionClass('SplFileObject'))->newInstanceWithoutConstructor(); return $file->fgets(); });
t('seek bad', fn () => (new SplFileObject('lines.txt'))->seek(-1));
t('fread bad', fn () => (new SplFileObject('lines.txt'))->fread(0));
t('max line bad', fn () => (new SplFileObject('lines.txt'))->setMaxLineLen(-1));
t('debug', function () { $file = new SplFileObject('lines.txt'); $dump = print_r($file, true); return str_replace(getcwd(), '<dir>', $dump); });

unset($file, $csv, $out);
array_map('unlink', glob("$directory/*"));
chdir('/');
rmdir($directory);
