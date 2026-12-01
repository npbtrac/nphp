<?php
trait Counter {
    private $count = 0;
    public static $created = 0;
    public function increment() { static $calls = 0; $calls++; $this->count++; return [$this->count, $calls]; }
    public static function create() { static::$created++; return new static; }
    abstract public function label();
}
trait Greeter {
    public function hello() { return 'Hello from ' . __TRAIT__ . ' in ' . __CLASS__ . ' (' . $this->label() . ')'; }
    public function increment() { return 'greeter'; }
}
trait Combined {
    use Counter, Greeter {
        Counter::increment insteadof Greeter;
        Greeter::increment as protected greeterIncrement;
        hello as public sayHello;
    }
    public function callGreeter() { return $this->greeterIncrement(); }
}
class Widget { use Combined; public function label() { return 'widget'; } }
class Gadget { use Combined; public function label() { return 'gadget'; } }
class SubWidget extends Widget {}
$widget = Widget::create();
var_dump($widget->increment(), $widget->increment());
$gadget = Gadget::create();
var_dump($gadget->increment());
$sub = SubWidget::create();
var_dump($sub->increment());
var_dump(Widget::$created, Gadget::$created, SubWidget::$created);
echo $widget->hello(), "\n", $widget->sayHello(), "\n", $widget->callGreeter(), "\n";
var_dump($widget);
var_dump($widget instanceof Widget);
abstract class Base { public function who() { return 'base'; } }
trait CallsParent { public function who() { return 'trait+' . parent::who(); } }
class Leaf extends Base { use CallsParent; }
echo (new Leaf)->who(), "\n";
class Own { use CallsParent; public function who() { return 'own'; } }
echo (new Own)->who(), "\n";
