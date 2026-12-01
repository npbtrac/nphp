<?php

$name = 'World';
$user = ['name' => 'Ada', 'langs' => ['php', 'rust']];
$obj = new stdClass();
$obj->title = 'Dr.';

// Single-quoted strings only understand \' and \\.
echo 'It\'s a \\ backslash, $name is not interpolated\n', "\n";

// Double-quoted strings: escapes and interpolation.
echo "Hello, $name!\n";
echo "Tab:\t| Dollar: \$name | Hex: \x41 | Octal: \101 | Unicode: \u{1F418}\n";
echo "Simple array: $user[name], nested: {$user['langs'][1]}\n";
echo "Property: $obj->title, braced: {$obj->title}\n";
echo "Dollar-brace: ${name}\n";
echo "Quotes: \"double\" and 'single'\n";

// Heredoc with interpolation.
$html = <<<HTML
    <p class="greeting">Hello, {$user['name']}!</p>
    <p>Languages: {$user['langs'][0]} and $name</p>
    HTML;
echo $html, "\n";

// Quoted heredoc label behaves the same.
echo <<<"EOT"
Quoted label: $name
EOT;
echo "\n";

// Nowdoc: no interpolation at all.
echo <<<'RAW'
  Raw: $name {$user['name']} \n
  RAW;
echo "\n";

// Heredoc as a function argument.
printf(<<<FMT
%s has %d languages\n
FMT, $user['name'], count($user['langs']));

// Empty heredoc.
$empty = <<<EMPTY
EMPTY;
var_dump($empty);

// Multibyte text is plain bytes to the lexer.
$vi = 'Xin chào thế giới';
echo $vi, ' (', strlen($vi), " bytes)\n";

// Quotes inside {$...} do not end the string.
$map = ['key' => 'value', "quote\"d" => 'tricky'];
echo "Nested: {$map["key"]} and {$map["quote\"d"]} and {$obj->title}\n";
echo "Call: {$user['langs'][strlen("ab") - 1]}\n";
