<?php
// Resources as values: conversions, comparisons, keys, type checks and
// the dump functions, on the command line's STDIN/STDOUT/STDERR and on
// memory streams.
function t($label, $callback) { try { $result = $callback(); echo $label, ': '; var_dump($result); } catch (Throwable $e) { echo $label, ': ', get_class($e), ': ', $e->getMessage(), "\n"; } }

var_dump(STDIN, STDOUT, STDERR);
$first = fopen('php://memory', 'w+');
$second = fopen('php://memory', 'w+');
t('casts', fn () => [(int) $first, (float) $first, (string) $first, (bool) $first, (array) $first, intval($first), strval($first), boolval($first), floatval($first)]);
t('object cast', fn () => (object) $first);
t('types', fn () => [gettype($first), get_debug_type($first), get_resource_type($first), get_resource_id($first), is_resource($first), is_scalar($first), is_numeric($first), is_int($first), is_null($first), is_object($first)]);
t('compare', fn () => [$first == $first, $first === $first, $first == $second, $first === $second, $first < $second, $first <=> $second, $first == 5, $first == '5', $first == 5.0, $first == true, $first == false, $first == null, $first == [], $first < [], $first == 'Resource id #5', $first != $second, $first !== $second]);
t('sort', function () use ($first, $second) { $items = [$second, 3, $first]; sort($items); return $items; });
t('in_array', fn () => [in_array($first, [5]), in_array($first, [5], true), in_array($first, [$first], true), array_search($second, [1, $second])]);
t('interpolate', fn () => "handle $first and {$second}");
t('concat', fn () => 'id ' . $first);
t('keys', fn () => [$first => 'a', $second => 'b']);
t('isset key', function () use ($first) { $items = [5 => 'x']; return [isset($items[$first]), $items[$first]]; });
t('add', fn () => $first + 1);
t('increment', function () use ($first) { $copy = $first; $copy++; return $copy; });
t('negate', fn () => -$first);
t('int param', function () use ($first) { $f = fn (int $x) => $x; return $f($first); });
t('string param', function () use ($first) { $f = fn (string $x) => $x; return $f($first); });
t('mixed param', function () use ($first) { $f = fn (mixed $x) => $x; return $f($first); });
t('strlen', fn () => strlen($first));
t('serialize', fn () => serialize([$first, 'x']));
t('json', fn () => [json_encode($first), json_last_error_msg(), json_encode([$first], JSON_PARTIAL_OUTPUT_ON_ERROR)]);
t('var_export', fn () => var_export([$first], true));
t('print_r', fn () => print_r([$first], true));
t('settype', function () use ($first) { $copy = $first; settype($copy, 'int'); return $copy; });
t('empty', fn () => [empty($first), $first ?: 'no', $first ?? 'no']);
t('clone', fn () => clone $first);
t('foreach', function () use ($first) { foreach ($first as $item) {} return 'done'; });
t('array_sum', fn () => array_sum([$first, 1]));
t('max', fn () => max($first, 1));

fclose($first);
t('closed', fn () => [$first, gettype($first), get_debug_type($first), get_resource_type($first), is_resource($first), (int) $first, (string) $first, (bool) $first, $first == $first]);
t('closed again', fn () => fclose($first));
t('get_resources', fn () => array_map('get_resource_type', get_resources()));
t('get_resources stream', fn () => array_keys(get_resources('stream')));
t('get_resources bad', fn () => get_resources('nope'));
t('resource type error', fn () => get_resource_type('x'));
unset($second);
t('freed', fn () => array_keys(get_resources()));
t('new id', fn () => fopen('php://memory', 'r'));
