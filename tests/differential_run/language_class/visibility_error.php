<?php
class Base {
    private $secret = 1;
    protected $guarded = 2;
    private function hidden() {}
    protected static function helper() { return 'helper'; }
    public static function callHelper() { return static::helper(); }
}
class Child extends Base {
    public function readSecret() { return $this->secret; }
}
echo Base::callHelper(), "\n";
echo (new Child)->readSecret();
echo "\n";
$base = new Base;
var_dump(isset($base->guarded), $base->guarded ?? 'no access');
$base->guarded = 5;
