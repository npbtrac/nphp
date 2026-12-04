<?php
// `$o->p[...] = v` and `A::$p[...] = v` on a typed property that holds
// nothing, null or false: an array when the type allows it, else a TypeError.
class Holder { public int $int_value; public ?string $text_value; public array|int $mixed_map; public iterable $iter_map; public mixed $any_map; }
$holder = new Holder;
foreach (['int_value', 'text_value', 'mixed_map', 'iter_map', 'any_map'] as $property_name) {
    try { $holder->$property_name['k'] = 1; var_dump($holder->$property_name); } catch (Error $e) { echo get_class($e), ": ", $e->getMessage(), "\n"; }
}
class StaticHolder { public static int $int_value; public static array $array_map; public static ?array $nullable_map; public static string|array $union_map; }
try { StaticHolder::$int_value['k'] = 1; } catch (Error $e) { echo get_class($e), ": ", $e->getMessage(), "\n"; }
StaticHolder::$array_map['k'][] = 1; var_dump(StaticHolder::$array_map);
var_dump(StaticHolder::$nullable_map['x'] ??= 5);
StaticHolder::$union_map[] = 2; var_dump(StaticHolder::$union_map);
class SecondBase { protected static array $typed_map; protected static ?array $null_map; protected static int $int_value;
  public array $own_map;
  public static function check_typed(): bool { return static::$typed_map[static::class] ??= true; }
  public static function add_null(): array { static::$null_map['x'] = 1; return static::$null_map; }
  public static function add_int(): void { try { static::$int_value[] = 1; } catch (Error $e) { echo get_class($e), ": ", $e->getMessage(), "\n"; } }
}
var_dump(SecondBase::check_typed(), SecondBase::add_null());
SecondBase::add_int();
$base_object = new SecondBase; $base_object->own_map['a'] = 1; var_dump($base_object->own_map);
