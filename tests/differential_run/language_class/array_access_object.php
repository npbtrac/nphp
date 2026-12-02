<?php
class Box implements ArrayAccess {
    public $data = [];
    function offsetExists($k): bool { echo "exists(", var_export($k, true), ")\n"; return isset($this->data[$k]); }
    function offsetGet($k): mixed { echo "get(", var_export($k, true), ")\n"; return $this->data[$k] ?? null; }
    function offsetSet($k, $v): void { echo "set(", var_export($k, true), ", ", json_encode($v), ")\n"; if ($k === null) $this->data[] = $v; else $this->data[$k] = $v; }
    function offsetUnset($k): void { echo "unset(", var_export($k, true), ")\n"; unset($this->data[$k]); }
}
$b = new Box;
$b['a'] = 1;
$b[] = 2;
echo $b['a'], "\n";
var_dump(isset($b['a']), isset($b['zz']), empty($b['a']), empty($b['zz']));
var_dump($b['a'] ?? 'd', $b['zz'] ?? 'd');
$b['a'] .= 'x';
$x = $b['a']++;
var_dump($x);
$b['n'] = [1];
$b['n'][] = 5;
var_dump($b->data['n']);
unset($b['a']);
unset($b['n'][0]);
$b['o'] = new Box;
$b['o']['inner'] = 7;
var_dump(isset($b['o']['inner']));
[$p, $q] = $b;
$b[1.5] = 'f';
$b[true] = 't';
$arr = ['x' => $b];
$arr['x']['deep'] = 9;
$r = &$b['ref'];
try { $b['k'] = &$x; } catch (Error $e) { echo get_class($e), ": ", $e->getMessage(), "\n"; }
class Plain {}
$p = new Plain;
try { $p['a'] = 1; } catch (Error $e) { echo $e->getMessage(), "\n"; }
try { echo $p['a']; } catch (Error $e) { echo $e->getMessage(), "\n"; }
try { var_dump(isset($p['a'])); } catch (Error $e) { echo $e->getMessage(), "\n"; }
try { unset($p['a']); } catch (Error $e) { echo $e->getMessage(), "\n"; }
try { var_dump(empty($p['a'])); } catch (Error $e) { echo $e->getMessage(), "\n"; }

// Roots other than a variable: a property, a static property, an array
// element, and `??=`.
class Holder
{
    public Box $box;
    public static ?Box $sharedBox = null;

    public function fill(): void
    {
        $this->box = new Box();
        $this->box['p'] = 1;
        $this->box['p'] += 2;
        self::$sharedBox = new Box();
        self::$sharedBox['s'] = 'static';
        unset(self::$sharedBox['s']);
    }
}
$holder = new Holder();
$holder->fill();
$boxList = [new Box()];
$boxList[0]['k'] = 'v';
$boxList[0]['k'] ??= 'kept';
$boxList[0]['m'] ??= 'set';
var_dump($boxList[0]->data, $holder->box->data);

// The value of an assignment is the assigned value.
$assignedValue = ($holder->box['q'] = 'q');
var_dump($assignedValue);

// offsetGet() returning an object lets nested writes reach it.
class Tree implements ArrayAccess
{
    private array $childMap = [];

    public function offsetExists(mixed $offset): bool { return isset($this->childMap[$offset]); }
    public function offsetGet(mixed $offset): mixed { return $this->childMap[$offset] ??= new Tree(); }
    public function offsetSet(mixed $offset, mixed $value): void { echo "Tree set $offset\n"; $this->childMap[$offset] = $value; }
    public function offsetUnset(mixed $offset): void { echo "Tree unset $offset\n"; unset($this->childMap[$offset]); }
}
$tree = new Tree();
$tree['a']['b']['c'] = 1;
unset($tree['a']['b']['c']);
var_dump(isset($tree['a']['b']), empty($tree['a']), isset($tree['x']['y']));

// An exception from a method stops the statement.
class Strict implements ArrayAccess
{
    public function offsetExists(mixed $offset): bool { throw new RuntimeException("exists $offset"); }
    public function offsetGet(mixed $offset): mixed { throw new RuntimeException("get $offset"); }
    public function offsetSet(mixed $offset, mixed $value): void { throw new RuntimeException("set $offset"); }
    public function offsetUnset(mixed $offset): void { throw new RuntimeException("unset $offset"); }
}
$strict = new Strict();
foreach (['read', 'isset', 'write', 'append', 'unset'] as $caseName) {
    try {
        match ($caseName) {
            'read' => $strict['r'],
            'isset' => isset($strict['i']),
            'write' => $strict['w'] = 1,
            'append' => $strict[] = 1,
            'unset' => (function () use ($strict) { unset($strict['u']); })(),
        };
    } catch (RuntimeException $caughtError) {
        echo $caseName, ': ', $caughtError->getMessage(), "\n";
    }
}
