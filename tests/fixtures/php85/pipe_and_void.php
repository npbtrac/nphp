<?php

declare(strict_types=1);

final readonly class Config
{
    public function __construct(public string $env = 'dev', public bool $debug = true) {}
}

#[\NoDiscard('the result tells you whether saving worked')]
function save(string $value): bool
{
    return $value !== '';
}

// Pipe operator: each step receives the previous result.
$slug = '  Hello PHP 8.5 World  '
    |> trim(...)
    |> strtolower(...)
    |> (fn(string $s): string => str_replace(' ', '-', $s))
    |> (fn(string $s): string => preg_replace('/[^a-z0-9-]/', '', $s));
echo $slug, "\n";

// (void) discards a #[\NoDiscard] result on purpose.
(void) save('x');

// clone with: copy a readonly object while changing properties.
$dev = new Config();
$prod = clone($dev, ['env' => 'prod', 'debug' => false]);
echo $prod->env, ' ', var_export($prod->debug, true), "\n";

// New array helpers.
$list = [3, 1, 2];
echo array_first($list), ' ', array_last($list), "\n";
