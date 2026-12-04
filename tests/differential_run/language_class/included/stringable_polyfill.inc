<?php
// php-parser's TokenPolyfill pattern: the class below has __toString(), so
// it implements Stringable and isn't declared before the file runs.
if (PHP_VERSION_ID >= 80000) {
    class StringablePolyfill extends ArrayObject {
    }
    return;
}

class StringablePolyfill {
    public function __toString(): string {
        return "polyfill";
    }
}
