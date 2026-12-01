<?php
class Base {
    public $pub = 10;
    protected $prot = 2;
    private $priv = 3;
    const LABEL = 'base';
    public static $count = 0;
    public function __construct() { static::$count++; echo "Base ctor\n"; }
    public function describe() { return static::class . ' ' . self::LABEL . ' ' . static::LABEL; }
    public function getPriv() { return $this->priv; }
    public static function create() { return new static(); }
}
class Child extends Base {
    const LABEL = 'child';
    private $priv = 'child-priv';
    public $extra = [1, 2];
    public function __construct() { parent::__construct(); echo "Child ctor\n"; }
    public function both() { return [$this->priv, parent::getPriv()]; }
}
$b = new Base;
var_dump($b);
$c = new Child;
var_dump($c);
echo $c->describe(), "\n";
var_dump($c->both());
var_dump(Base::$count, Child::$count);
$d = Child::create();
var_dump($d instanceof Base, $d instanceof Child, $b instanceof Child);
$c->extra[] = 3;
$c->pub += 5;
$c->pub++;
var_dump($c->extra, $c->pub);
echo get_class_test(), "\n";
function get_class_test() { return Child::class; }
$c->dyn = 1;
var_dump(isset($c->pub), isset($c->nope), $c->nope ?? 'dflt');
unset($c->pub);
var_dump($c);
$e = clone $c;
$e->extra[] = 99;
var_dump(count($c->extra), count($e->extra));
