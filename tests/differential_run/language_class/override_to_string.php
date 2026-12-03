<?php
// #[\Override] on __toString(): it overrides Stringable's method, which
// every class with __toString() implements (brick/math's BigNumber).
abstract readonly class NumberBase implements JsonSerializable, Stringable
{
    #[\Override]
    public function __toString(): string
    {
        return "base";
    }

    #[\Override]
    public function jsonSerialize(): string
    {
        return "json";
    }
}

final readonly class WholeNumber extends NumberBase
{
}

class PlainText
{
    #[\Override]
    public function __toString(): string
    {
        return "plain";
    }
}

echo new WholeNumber(), " ", json_encode(new WholeNumber()), " ", new PlainText(), "\n";
var_dump(new PlainText() instanceof Stringable);
