<?php
// An autoloader is resolved in the scope it was registered from, once, as
// PHP's zend_fcall_info_cache keeps it: a protected method registered from
// another class always goes through __call, even when the autoloader later
// runs inside the class itself (php-src's ext/spl/tests/bug73896.phpt).

class ScopeRegistrar
{
    public static function registerThrough(callable|array $loader_callable): void
    {
        call_user_func_array('spl_autoload_register', [$loader_callable]);
    }
}

class GuardedLoader
{
    public function __construct()
    {
        ScopeRegistrar::registerThrough([$this, 'loadClass']);
    }

    public function __call($method_name, $argument_items)
    {
        echo "__call($method_name, {$argument_items[0]})\n";
        $this->loadInside();
    }

    protected function loadClass($class_name)
    {
        echo "protected loadClass($class_name)\n";
    }

    public function loadInside()
    {
        // Autoloading from inside the class still goes through __call.
        class_exists('InnerMissingClass');
    }
}

class SelfRegisteringLoader
{
    public function registerSelf(): void
    {
        spl_autoload_register([$this, 'loadClass']);
    }

    private function loadClass($class_name)
    {
        echo "private loadClass($class_name) called directly\n";
    }
}

$guarded_loader = new GuardedLoader();
var_dump(class_exists('OuterMissingClass'));
spl_autoload_unregister([$guarded_loader, 'loadClass']);

$self_loader = new SelfRegisteringLoader();
$self_loader->registerSelf();
var_dump(class_exists('ThirdMissingClass'));
