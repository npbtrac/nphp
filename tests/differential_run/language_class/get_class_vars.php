<?php
// get_class_vars(): declared defaults the calling scope can see, instance
// properties first, then static ones (their defaults, not current values).
class ParentModel { public $pub_value = 1; protected $prot_value = [2]; private $priv_value = 3; public static $static_value = 's'; private static $hidden_static = 'h'; public int $typed_value; protected static int $typed_static;
  public static function read_inside(): array { return get_class_vars(static::class); } }
class ChildModel extends ParentModel { public $child_value = self::CONST_VALUE; const CONST_VALUE = 'c'; private $child_private = 'p'; }
ParentModel::$static_value = 'changed';
var_dump(get_class_vars('ChildModel'), ChildModel::read_inside(), ParentModel::read_inside());
try { get_class_vars('MissingClass'); } catch (TypeError $e) { echo $e->getMessage(), "\n"; }
