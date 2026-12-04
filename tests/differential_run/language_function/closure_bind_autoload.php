<?php
// Closure::bind() and bindTo() autoload a scope given as a class name.
spl_autoload_register(function ($class_name) { echo "autoload $class_name\n"; if ($class_name === 'LazyScope') { eval('class LazyScope { private $secret_value = 7; }'); } });
$closure_value = function () { return $this->secret_value ?? 'none'; };
$bound_value = Closure::bind(fn () => static::class, null, 'LazyScope');
var_dump($bound_value());
$other_value = (function () { return self::class; })->bindTo(null, 'MissingScope');
var_dump($other_value);
