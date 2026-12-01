<?php
trait First { public function run() { return 'first'; } }
trait Second { public function run() { return 'second'; } }
enum Mode: string { case On = 'on'; case Off = 'off'; }
var_dump(Mode::tryFrom('maybe'));
echo Mode::from('maybe');
