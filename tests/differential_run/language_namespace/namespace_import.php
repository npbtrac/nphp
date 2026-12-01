<?php
namespace A { function f() { return "A"; } const X = "AX"; }
namespace B {
    use function A\f;
    use function A\f as g;
    use const A\X;
    use A\Sub;
    echo f(), g(), X, "\n";
    echo \A\f(), "\n";
    echo Y;
}
