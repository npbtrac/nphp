<?php
// A top-level class is declared before the file runs, unless it implements
// an interface: __toString() makes it implement Stringable.

var_dump(class_exists('PlainEarlyClass', false));
var_dump(class_exists('StringableLateClass', false));
var_dump(class_exists('UpperCaseStringableClass', false));

class PlainEarlyClass {
}

class StringableLateClass {
    public function __toString(): string {
        return "late";
    }
}

class UpperCaseStringableClass {
    public function __TOSTRING(): string {
        return "upper";
    }
}

var_dump(class_exists('StringableLateClass', false), (string) new StringableLateClass());
var_dump(new UpperCaseStringableClass() instanceof Stringable);

require __DIR__ . '/included/stringable_polyfill.inc';
var_dump(get_parent_class('StringablePolyfill'));
