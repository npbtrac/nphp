<?php
// isset(), empty() and ?? on an element of a typed static property with no
// value yet are quiet; reading it still throws.
class Holder { protected static array $table_map; public static ?int $count_value;
  static function check_items() {
    var_dump(isset(static::$table_map['x']), isset(static::$table_map), static::$table_map['x'] ?? 'dflt', empty(static::$table_map['y']), isset(self::$count_value), self::$count_value ?? 'none');
    try { var_dump(static::$table_map['x']); } catch (Error $e) { echo $e->getMessage(), "\n"; }
  } }
Holder::check_items();
