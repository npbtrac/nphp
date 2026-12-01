<?php

declare(strict_types=1);

namespace App\Model;

use Countable;
use InvalidArgumentException as InvalidArg;
use function strtoupper;
use const PHP_EOL;

#[\Attribute(\Attribute::TARGET_CLASS)]
final class Entity
{
    public function __construct(public string $table = '') {}
}

interface HasName
{
    const PREFIX = 'name:';

    public function name(): string;
}

trait Greets
{
    public function greet(): string
    {
        return 'Hello from ' . __TRAIT__ . ' in ' . __CLASS__;
    }
}

enum Suit: string
{
    case Hearts = 'H';
    case Spades = 'S';

    public function color(): string
    {
        return match ($this) {
            self::Hearts => 'Red',
            self::Spades => 'Black',
        };
    }
}

abstract class Base implements HasName, Countable
{
    use Greets;

    protected static int $instances = 0;

    public function __construct()
    {
        static::$instances++;
    }

    abstract public function name(): string;

    public function count(): int
    {
        return self::$instances;
    }
}

#[Entity(table: 'users')]
class User extends Base
{
    // PHP 8.4 property hooks.
    public string $email {
        get => strtolower($this->email);
        set(string $value) {
            if (!str_contains($value, '@')) {
                throw new InvalidArg('Invalid email for ' . __PROPERTY__);
            }
            $this->email = $value;
        }
    }

    // PHP 8.4 asymmetric visibility.
    public private(set) int $logins = 0;

    public function __construct(
        private readonly string $first,
        protected ?string $last = null,
    ) {
        parent::__construct();
    }

    public function name(): string
    {
        return HasName::PREFIX . $this->first . ($this->last ? " {$this->last}" : '');
    }

    public function login(): static
    {
        $this->logins++;
        return $this;
    }
}

final readonly class Point
{
    public function __construct(public int $x = 0, public int $y = 0) {}

    public function withX(int $x): self
    {
        return new self($x, $this->y);
    }
}

// PHP 8.4: method call on `new` without wrapping parentheses.
$user = new User('Ada', 'Lovelace')->login()->login();
$user->email = 'ADA@Example.com';
echo $user->name(), ' ', $user->email, ' logins=', $user->logins, PHP_EOL;
echo $user->greet(), PHP_EOL;
echo count($user), ' ', $user instanceof HasName ? 'is HasName' : 'no', PHP_EOL;

echo Suit::from('H')->color(), ' ', Suit::Spades->name, ' ', Suit::class, PHP_EOL;

$p = new Point(1, 2)->withX(5);
echo "Point($p->x, $p->y)", PHP_EOL;

// Closures, arrow functions and first-class callables.
$factor = 3;
$triple = function (int $n) use ($factor): int {
    return $n * $factor;
};
$double = fn(int $n): int => $n * 2;
$upper = strtoupper(...);
$static = static fn() => __FUNCTION__;
echo $triple(2), ' ', $double(2), ' ', $upper('abc'), ' ', $static(), PHP_EOL;

// Nullsafe operator and keywords used as member names.
$maybe = null;
var_dump($maybe?->class?->list);

// Generators.
function counter(int $max): \Generator
{
    for ($i = 1; $i <= $max; $i++) {
        yield $i;
    }
    yield from ['a' => 'x', 'b' => 'y'];
    return 'done';
}
$gen = counter(2);
foreach ($gen as $key => $value) {
    echo "$key=$value ";
}
echo $gen->getReturn(), PHP_EOL;

// Variadics and named arguments.
function sum(int ...$numbers): int
{
    return array_sum($numbers);
}
echo sum(...[1, 2, 3]), ' ', str_pad(string: 'x', length: 3, pad_string: '-'), PHP_EOL;

// Anonymous class and magic constants.
$anon = new class {
    public function where(): string
    {
        return __NAMESPACE__ . ' ' . __LINE__ . ' ' . __METHOD__;
    }
};
echo $anon->where(), PHP_EOL;
echo basename(__FILE__), ' ', basename(__DIR__), PHP_EOL;
