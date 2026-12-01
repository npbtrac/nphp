<?php
interface Named { public $name { get; } }
class Person implements Named {
    public $first = 'Ada';
    public $last = 'Lovelace';
    // Virtual: no hook uses $this->name, so it has no storage.
    public $name { get => $this->first . ' ' . $this->last; }
    public $email = '' {
        get { return "<{$this->email}>"; }
        set { $this->email = strtolower_test($value); }
    }
    public $visits = 0 { get => $this->visits * 10; }
    public function __construct(public $age = 0 { set => $value < 0 ? 0 : $value; }) {}
}
function strtolower_test($text) { return $text . '!'; }
$person = new Person(-5);
echo $person->name, "\n", $person->email, "\n";
$person->email = 'ADA';
echo $person->email, "\n";
$person->visits++;
$person->visits += 2;
var_dump($person->visits, isset($person->name), $person->age);
var_dump($person);
class Base { public $level = 1 { get => $this->level * 100; } }
class Child extends Base {
    public $level { get => parent::$level::get() + 1; set { echo "set {$value}\n"; parent::$level::set($value); } }
}
$child = new Child;
var_dump($child->level);
$child->level = 3;
var_dump($child->level);
abstract class Shape { abstract public $sides { get; } }
class Square extends Shape { public $sides = 4; }
var_dump((new Square)->sides);
try_write($person);
function try_write($person) { $person->name = 'Grace'; }
