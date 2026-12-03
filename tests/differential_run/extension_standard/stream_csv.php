<?php
// fgetcsv(), fputcsv() and fscanf() on streams; str_getcsv() shares the
// CSV reader.
function t($label, $callback) { try { $result = $callback(); echo $label, ': ', json_encode($result), "\n"; } catch (Throwable $e) { echo $label, ': ', get_class($e), ': ', $e->getMessage(), "\n"; } }
function memory($text) { $stream = fopen('php://memory', 'w+'); fwrite($stream, $text); rewind($stream); return $stream; }

$csv = "a,b,c\n\"quoted, field\",\"with \"\"doubled\"\" quotes\",plain\n\n\"multi\nline\r\nfield\",x\n  \"spaced\"  ,  open  \n\"escaped \\\" quote\",z\n\"unterminated\nto the end";
$stream = memory($csv);
$rows = [];
while (($row = fgetcsv($stream, null, ',', '"', '\\')) !== false) { $rows[] = $row; }
t('rows', fn () => $rows);
t('length', function () { $stream = memory("abcdef,ghi\njk\n"); return [fgetcsv($stream, 4, ',', '"', '\\'), fgetcsv($stream, 0, ',', '"', '\\'), fgetcsv($stream, 0, ',', '"', '\\')]; });
t('separator', fn () => fgetcsv(memory("a;'b;c';d\n"), null, ';', "'", '\\'));
t('no escape', fn () => fgetcsv(memory("\"a\\\"b\",c\n"), null, ',', '"', ''));
t('crlf', fn () => fgetcsv(memory("x,y\r\n"), null, ',', '"', '\\'));
t('default escape', fn () => fgetcsv(memory("p,q\n")));
t('bad separator', fn () => fgetcsv(memory("x"), null, ',,', '"', '\\'));
t('bad enclosure', fn () => fgetcsv(memory("x"), null, ',', '', '\\'));
t('bad escape', fn () => fgetcsv(memory("x"), null, ',', '"', 'ab'));
t('bad length', fn () => fgetcsv(memory("x"), -1, ',', '"', '\\'));
t('str_getcsv', fn () => [str_getcsv("a,\"b\nc\",d", ',', '"', '\\'), str_getcsv("\"open", ',', '"', '\\'), str_getcsv("", ',', '"', '\\'), str_getcsv(" \"x\" , y ", ',', '"', '\\'), str_getcsv("\"a\"\"b\"", ',', '"', '\\')]);

$out = fopen('php://memory', 'w+');
t('fputcsv', fn () => [fputcsv($out, ['plain', 'with space', 'comma,inside', 'quote"inside', "new\nline", 'tab	x', 'back\\slash', 'esc\\"aped', 12, 1.5, true, null], ',', '"', '\\'), fputcsv($out, ['a', 'b'], ';', "'", '', "\r\n"), fputcsv($out, [], ',', '"', '\\'), fputcsv($out, ['x'])]);
rewind($out);
t('written', fn () => stream_get_contents($out));
t('round trip', function () { $stream = fopen('php://memory', 'w+'); $fields = ['a "b"', "c\nd", 'e,f', '']; fputcsv($stream, $fields, ',', '"', '\\'); rewind($stream); return fgetcsv($stream, null, ',', '"', '\\') === $fields; });
t('fputcsv object', fn () => fputcsv(fopen('php://memory', 'w'), [new class { function __toString() { return 'obj'; } }], ',', '"', '\\'));

$scan = memory("42 apples 3.5\nname: Bob\nlast");
t('fscanf array', fn () => fscanf($scan, "%d %s %f"));
t('fscanf vars', function () use ($scan) { $count = fscanf($scan, "name: %s", $name); return [$count, $name]; });
t('fscanf short', fn () => fscanf($scan, "%d"));
t('fscanf end', fn () => fscanf($scan, "%s"));
t('fscanf closed', function () { $stream = memory('x'); fclose($stream); return fscanf($stream, '%s'); });
t('fscanf type', fn () => fscanf('x', '%s'));
t('fscanf count', function () { $stream = memory("1 2\n"); return fscanf($stream, "%d %d", $one); });
