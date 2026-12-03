<?php
// token_get_all(), token_name() and PhpToken.

$sourceCode = <<<'CODE'
<html><?php
declare(strict_types=1);
namespace App\Models;

use Some\Other\Thing as Alias;

#[Attribute]
final class User extends \Base implements Countable
{
    public const int LIMIT = 0x1F + 0b101 + 0o17 + 1_000 + 1.5e3;
    private ?string $name = null;
    public private(set) array $items = [];

    /** Docs. */
    public function greet(string $prefix = 'Hi', int &...$rest): static|null
    {
        $text = "Hello {$this->name}, $prefix! ${prefix} $rest[0] $rest[key] $this->name";
        $text .= <<<EOT
            Name: $this->name
            Raw \$money and \{$prefix}
            EOT;
        $raw = <<<'RAW'
        nothing $here
        RAW;
        $value = $this?->name ?? 'none';
        $closure = fn ($x) => $x ** 2 <=> $x << 1;
        $result = match (true) { default => (int) $value . (string) 1 };
        $piped = $value |> strlen(...);
        return $this;
    }
}
// line comment
# hash comment
/* block */
echo `ls -la`, PHP_EOL;
?>
trailing html
CODE;

foreach (token_get_all($sourceCode) as $token) {
    if (is_array($token)) {
        echo $token[2], ' ', token_name($token[0]), ' ', json_encode($token[1]), "\n";
    } else {
        echo '  ', json_encode($token), "\n";
    }
}

echo "--- PhpToken\n";
$tokenItems = PhpToken::tokenize('<?php echo $a + 1; // done', TOKEN_PARSE);
foreach ($tokenItems as $token) {
    echo $token->line, ':', $token->pos, ' ', $token->getTokenName(), ' ', json_encode((string) $token),
        ' ignorable=', var_export($token->isIgnorable(), true),
        ' is=', var_export($token->is([T_ECHO, ';']), true), "\n";
}

class MyToken extends PhpToken
{
    public function describeToken(): string
    {
        return strtoupper($this->getTokenName() ?? '?');
    }
}
echo implode(',', array_map(fn ($token) => $token->describeToken(), MyToken::tokenize('<?php $x;'))), "\n";
var_dump(get_class(MyToken::tokenize('<?php 1;')[1]));

$constructed = new PhpToken(T_STRING, 'abc', 3, 7);
var_dump($constructed->id === T_STRING, $constructed->text, $constructed->line, $constructed->pos);
var_dump((new PhpToken(59, ';'))->getTokenName(), (new PhpToken(10000, 'x'))->getTokenName(), (new PhpToken(59, ';'))->line);
var_dump(token_name(T_DOUBLE_COLON), token_name(T_PAAMAYIM_NEKUDOTAYIM), token_name(-1), token_name(59));
foreach ([fn () => $constructed->is(1.5), fn () => $constructed->is([[]]), fn () => token_get_all('<?php function (', TOKEN_PARSE)] as $failingCall) {
    try {
        $failingCall();
    } catch (Throwable $error) {
        echo get_class($error), "\n";
    }
}

echo "--- TOKEN_PARSE names\n";
foreach (PhpToken::tokenize('<?php class A { const LIST = 1; function list() {} } A::list(); $a->class; A::class;', TOKEN_PARSE) as $token) {
    if (!$token->isIgnorable()) {
        echo $token->getTokenName(), ' ';
    }
}
echo "\n";
echo json_encode(token_get_all("<?php __halt_compiler();raw data\nmore")), "\n";
echo json_encode(token_get_all('<?php 0x7FFFFFFFFFFFFFFF; 0xFFFFFFFFFFFFFFFF; 99999999999999999999;')), "\n";
